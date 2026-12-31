// 仅供桌面兼容测试。两个随机回环端口共用同一内存中继，不读写登记文件或证书。
package main

import (
	"fmt"
	"io"
	"log"
	"net"
	"net/http"
	"net/http/httptest"
	"os"

	"remote-voice/server/internal/server"
)

func main() {
	shared, err := net.Listen("tcp4", "127.0.0.1:0")
	if err != nil {
		log.Fatal(err)
	}
	defer shared.Close()
	srv := server.New(server.Config{PersonalPairing: true, Logger: log.New(io.Discard, "", 0)})
	go func() {
		if err := srv.Serve(shared); err != nil {
			log.Fatal(err)
		}
	}()

	// 模拟本地代理在 TLS 终止后添加的来源地址，实际升级和认证使用正式处理器。
	relay := srv.RelayHTTPHandler()
	personal := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		r.Header.Set("X-Real-IP", "127.0.0.1")
		relay.ServeHTTP(w, r)
	}))
	defer personal.Close()
	defer srv.Close()
	fmt.Println(shared.Addr(), personal.Listener.Addr())
	// 父进程退出或测试失败时管道关闭，退出并回收两个监听端口。
	_, _ = io.Copy(io.Discard, os.Stdin)
}
