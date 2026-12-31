package server

import (
	"encoding/json"
	"io"
	"log"
	"net"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"remote-voice/server/internal/protocol"
)

func TestPersonalPairing(t *testing.T) {
	srv := New(Config{PersonalPairing: true, Logger: log.New(io.Discard, "", 0)})
	defer srv.Close()
	shared := hashPassword(t, "legacy-password")
	if err := srv.deviceStore.SetPasswordHash(shared); err != nil {
		t.Fatal(err)
	}
	proxy := httptest.NewServer(srv.RelayHTTPHandler())
	defer proxy.Close()
	auth := func(req protocol.AuthRequest) net.Conn {
		conn := dialRelayUpgrade(t, proxy.Listener.Addr().String(), nil)
		req.Proto = protocol.ProtoVersion
		payload, err := json.Marshal(req)
		if err != nil {
			t.Fatal(err)
		}
		if err = protocol.WriteFrame(conn, protocol.FrameAuth, payload); err != nil {
			t.Fatal(err)
		}
		return conn
	}
	ok := func(req protocol.AuthRequest) net.Conn {
		conn := auth(req)
		expectFrame(t, conn, protocol.FrameAuthOK, 2*time.Second)
		return conn
	}
	reject := func(req protocol.AuthRequest, code string) {
		conn := auth(req)
		if got := string(expectAuthErr(t, conn)); got != code {
			t.Fatalf("want %s, got %s", code, got)
		}
		conn.Close()
	}
	newMac := func(c string) protocol.AuthRequest {
		key := strings.Repeat(c, 64)
		return protocol.AuthRequest{Role: protocol.RolePairedMac, DeviceID: "pair-" + credentialDigest(key), DeviceKey: key, Secret: hashPassword(t, "phone-"+c)}
	}
	a, b := newMac("a"), newMac("b")
	bad := a
	bad.DeviceKey = b.DeviceKey
	reject(bad, protocol.ReasonInvalidDevice)
	mac := ok(a)
	registerAndWait(t, mac, "客厅", "should-not-change-global")
	other := ok(b)
	registerAndWait(t, other, "书房", "")
	duplicate := auth(a)
	expectFrame(t, mac, protocol.FramePing, time.Second)
	if err := protocol.WriteFrame(mac, protocol.FramePong, nil); err != nil {
		t.Fatal(err)
	}
	if got := string(expectAuthErr(t, duplicate)); got != protocol.ReasonDeviceBusy {
		t.Fatal(got)
	}
	// 个人配对不允许更改全局密码，不出现在共享目录。
	legacy := ok(protocol.AuthRequest{Role: protocol.RolePhone, Secret: shared})
	if len(mustRequestList(t, legacy).Macs) != 0 {
		t.Fatal("个人设备出现在共享目录")
	}
	reject(protocol.AuthRequest{Role: protocol.RolePhone, Secret: shared, Target: a.DeviceID}, protocol.ReasonInvalidTarget)
	reject(protocol.AuthRequest{Role: protocol.RolePairedPhone, Target: b.DeviceID, Secret: a.Secret}, protocol.ReasonInvalidSecret)
	reject(protocol.AuthRequest{Role: protocol.RolePairedPhone}, protocol.ReasonBadRequest)
	directory := ok(protocol.AuthRequest{Role: protocol.RolePairedPhone, Pairs: map[string]string{a.DeviceID: a.Secret, b.DeviceID: a.Secret}})
	checkList := func(online, busy bool) {
		t.Helper()
		list := mustRequestList(t, directory).Macs
		if len(list) != 2 {
			t.Fatal(list)
		}
		for _, entry := range list {
			if entry.DeviceID == a.DeviceID && online {
				if !entry.Online || entry.Busy != busy || entry.Name != "客厅" {
					t.Fatal(entry)
				}
			} else if entry.Name != "" || entry.Online || entry.Busy {
				t.Fatalf("泄露未授权设备信息 %+v", entry)
			}
		}
	}
	checkList(true, false)
	req := protocol.AuthRequest{Role: protocol.RolePairedPhone, Target: a.DeviceID, Secret: a.Secret}
	phone := ok(req)
	expectFrame(t, phone, protocol.FramePeerState, time.Second)
	reject(req, protocol.ReasonPeerBusy)
	checkList(true, true)
	for _, typ := range []byte{protocol.FrameTalk, protocol.FrameAudio, protocol.FrameTalk} {
		if err := protocol.WriteFrame(phone, typ, []byte{1}); err != nil {
			t.Fatal(err)
		}
		if got := expectFrame(t, mac, typ, time.Second); len(got) != 1 || got[0] != 1 {
			t.Fatal(got)
		}
	}
	mac.Close()
	expectFrame(t, phone, protocol.FramePeerState, time.Second)
	checkList(false, false)
	reject(req, protocol.ReasonInvalidTarget)
	// 同一台 Mac 恢复后仍可用原配对。轮换后只允许新凭据。
	mac = ok(a)
	registerAndWait(t, mac, "客厅", "")
	checkList(true, false)
	phone = ok(req)
	expectFrame(t, phone, protocol.FramePeerState, time.Second)
	mac.Close()
	expectFrame(t, phone, protocol.FramePeerState, time.Second)
	a.Secret = hashPassword(t, "rotated")
	mac = ok(a)
	registerAndWait(t, mac, "客厅", "")
	checkList(false, false)
	reject(req, protocol.ReasonInvalidSecret)
	req.Secret = a.Secret
	ok(req)
	srv.mu.Lock()
	defer srv.mu.Unlock()
	if len(srv.deviceStore.Devices()) != 0 || srv.deviceStore.PasswordHash() != shared {
		t.Fatal("个人模式改写了共享登记")
	}
}

func TestPersonalPairingOptIn(t *testing.T) {
	srv := New(Config{})
	defer srv.Close()
	proxy := httptest.NewServer(srv.RelayHTTPHandler())
	defer proxy.Close()
	conn := dialRelayUpgrade(t, proxy.Listener.Addr().String(), nil)
	payload, _ := json.Marshal(protocol.AuthRequest{Role: protocol.RolePairedPhone, Proto: 4})
	if err := protocol.WriteFrame(conn, protocol.FrameAuth, payload); err != nil {
		t.Fatal(err)
	}
	if got := string(expectAuthErr(t, conn)); got != protocol.ReasonBadRequest {
		t.Fatal(got)
	}
}

// 模拟代理未及时关闭的旧 TCP 会话，旧会话退出不能误删新占位。
func TestPersonalSilentSessionReconnect(t *testing.T) {
	srv := New(Config{PersonalPairing: true, Logger: log.New(io.Discard, "", 0)})
	defer srv.Close()
	proxy := httptest.NewServer(srv.RelayHTTPHandler())
	defer proxy.Close()
	key := strings.Repeat("c", 64)
	id := "pair-" + credentialDigest(key)
	payload, _ := json.Marshal(protocol.AuthRequest{Role: protocol.RolePairedMac, Proto: 4, DeviceID: id, DeviceKey: key, Secret: hashPassword(t, "temp")})
	dialMac := func() net.Conn {
		c := dialRelayUpgrade(t, proxy.Listener.Addr().String(), nil)
		if err := protocol.WriteFrame(c, protocol.FrameAuth, payload); err != nil {
			t.Fatal(err)
		}
		return c
	}
	old := dialMac()
	expectFrame(t, old, protocol.FrameAuthOK, time.Second)
	current := dialMac()
	expectFrame(t, old, protocol.FramePing, time.Second)
	expectFrame(t, current, protocol.FrameAuthOK, 4*time.Second)
	old.SetReadDeadline(time.Now().Add(time.Second))
	if _, _, err := protocol.ReadFrame(old); err == nil {
		t.Fatal("失联会话仍未关闭")
	}
	registerAndWait(t, current, "重连", "")
	srv.mu.Lock()
	defer srv.mu.Unlock()
	if active := srv.pairOnline[id]; active == nil || srv.macs[active].name != "重连" {
		t.Fatal("新会话占位被删除")
	}
}
