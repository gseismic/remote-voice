package server

import (
	"encoding/json"
	"strings"
	"time"

	"remote-voice/server/internal/protocol"
)

const maxPairs = 32

func validPairID(id string) bool {
	digest, ok := strings.CutPrefix(id, "pair-")
	return ok && validCredentialHash(digest)
}

// 个人配对仅用在线索引，不获得管理员登记、读取全服目录或修改共享密码的能力。
// 目录请求携带手机自己的配对记录，离线也可轮询，逐项验证后才能看到在线信息。
func (s *Server) authPaired(sess *session, req protocol.AuthRequest) bool {
	if !s.cfg.PersonalPairing || sess.allowEnrollment {
		sess.reject(protocol.ReasonBadRequest, "personal pairing unavailable")
		return false
	}
	isMac := req.Role == protocol.RolePairedMac
	switch {
	case isMac:
		if !validDeviceKey(req.DeviceKey) || req.DeviceID != "pair-"+credentialDigest(req.DeviceKey) || !validCredentialHash(req.Secret) {
			sess.reject(protocol.ReasonInvalidDevice, "invalid personal device")
			return false
		}
		sess.role, sess.deviceID, sess.pairSecret = protocol.RoleMac, req.DeviceID, lowerHex(req.Secret)
	case req.Target != "":
		if !validPairID(req.Target) || !validCredentialHash(req.Secret) {
			sess.reject(protocol.ReasonBadRequest, "invalid pairing target")
			return false
		}
		sess.role = protocol.RolePhone
		sess.pairs = map[string]string{req.Target: lowerHex(req.Secret)}
	default:
		if len(req.Pairs) == 0 || len(req.Pairs) > maxPairs {
			sess.reject(protocol.ReasonBadRequest, "invalid pairing count")
			return false
		}
		for id, secret := range req.Pairs {
			if !validPairID(id) || !validCredentialHash(secret) {
				sess.reject(protocol.ReasonBadRequest, "invalid pairing")
				return false
			}
			req.Pairs[id] = lowerHex(secret)
		}
		sess.role, sess.pairs = protocol.RolePhone, req.Pairs
	}

	ip, now := hostOnly(sess.peer), time.Now()
	if !isMac && req.Target != "" && s.rate.locked(ip, now) {
		sess.reject(protocol.ReasonRateLimited, "rate limited")
		return false
	}
	s.mu.Lock()
	if s.closed {
		s.mu.Unlock()
		return false
	}
	// 个人会话不落盘，同时限制总数和单个来源的活跃连接。
	sameIP := 0
	for active := range s.pairSessions {
		if hostOnly(active.peer) == ip {
			sameIP++
		}
	}
	if len(s.pairSessions) >= 256 || sameIP >= 64 {
		s.mu.Unlock()
		sess.reject(protocol.ReasonRateLimited, "pairing capacity reached")
		return false
	}
	if isMac {
		old := s.pairOnline[sess.deviceID]
		if old != nil {
			if old.probe != nil {
				s.mu.Unlock()
				sess.reject(protocol.ReasonDeviceBusy, "reconnect in progress")
				return false
			}
			probe := make(chan bool, 1)
			old.probe = probe
			s.mu.Unlock()
			// 失联时单向写也可能阻塞，不能让新 AUTH 一直等旧连接。
			go old.writeFrame(protocol.FramePing, nil)
			var alive bool
			select {
			case alive = <-probe:
			case <-time.After(2 * time.Second):
			}
			s.mu.Lock()
			old.probe = nil
			current := s.pairOnline[sess.deviceID]
			if s.closed || (current != nil && (current != old || alive)) {
				s.mu.Unlock()
				sess.reject(protocol.ReasonDeviceBusy, "device already online")
				return false
			}
		}
		s.pairSessions[sess] = struct{}{}
		s.pairOnline[sess.deviceID] = sess
		s.macs[sess] = &macReg{sess: sess, deviceID: sess.deviceID, name: "Mac"}
		s.mu.Unlock()
		if old != nil {
			old.close()
		}
		return true
	}
	if req.Target == "" {
		s.pairSessions[sess] = struct{}{}
		s.mu.Unlock()
		sess.writeFrame(protocol.FrameAuthOK, []byte("{}"))
		return true
	}
	mac := s.pairOnline[req.Target]
	if mac == nil {
		s.mu.Unlock()
		sess.reject(protocol.ReasonInvalidTarget, "paired Mac offline")
		return false
	}
	if !constantTimeEqual(mac.pairSecret, sess.pairs[req.Target]) {
		s.mu.Unlock()
		s.rate.fail(ip, now)
		sess.reject(protocol.ReasonInvalidSecret, "pairing expired")
		return false
	}
	if mac.bridge == nil {
		s.pairSessions[sess] = struct{}{}
	}
	return s.bridgeLocked(sess, mac, s.macs[mac].name, req.Target)
}

func (s *Server) listPaired(sess *session) {
	infos := make([]protocol.MacInfo, 0, len(sess.pairs))
	s.mu.Lock()
	for id, secret := range sess.pairs {
		info := protocol.MacInfo{DeviceID: id}
		if mac := s.pairOnline[id]; mac != nil && constantTimeEqual(mac.pairSecret, secret) {
			info.Name, info.Online, info.Busy = s.macs[mac].name, true, mac.bridge != nil
		}
		infos = append(infos, info)
	}
	s.mu.Unlock()
	payload, err := json.Marshal(protocol.ListPayload{Macs: infos})
	if err == nil {
		sess.writeFrame(protocol.FrameList, payload)
	}
}
