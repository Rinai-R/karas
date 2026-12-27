package hc

import "syscall"

func init() {
	processAttrs = &syscall.SysProcAttr{HideWindow: true}
}
