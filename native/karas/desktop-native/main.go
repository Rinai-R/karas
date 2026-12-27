//go:build !js

// Karas desktop, native: pure-Go Metal/D3D GPU client built on MIT Alma
// desktop-native (mygo/ui) + in-process pure-Go server-go (zero Electron,
// zero Node sidecar).
package main

import (
	"context"
	"flag"
	"log"
	"os"
	"path/filepath"
	"runtime"
	"sync/atomic"
	"time"

	"github.com/egoist/mygo"
	"github.com/egoist/mygo/ui"

	"github.com/yetone/alma/desktop-native/internal/app"
	"github.com/yetone/alma/desktop-native/internal/herdr"
	"github.com/yetone/alma/desktop-native/internal/nupdate"
	"github.com/yetone/alma/server-go/embedded"
)

func karasDataDir() string {
	if d := os.Getenv("KARAS_DATA_HOME"); d != "" {
		if abs, err := filepath.Abs(d); err == nil {
			return abs
		}
		return d
	}
	home, err := os.UserHomeDir()
	if err != nil {
		return ".karas-native"
	}
	base := os.Getenv("XDG_CONFIG_HOME")
	if base == "" {
		base = filepath.Join(home, ".config")
	}
	return filepath.Join(base, "karas", "native")
}
func main() {
	capture := flag.String("capture", "", "render the real Metal GPU window in the background to a PNG, then quit")
	captureMatch := flag.String("capture-match", "", "optional substring to pick a live pane before -capture")
	captureSettings := flag.String("capture-settings", "", "open Karas Settings on this page before -capture (e.g. home, config)")
	captureTerminal := flag.Bool("capture-terminal", false, "switch active pane to Terminal view before -capture")
	dataFlag := flag.String("data", "", "override Karas native data directory")
	flag.Parse()
	os.Args = []string{os.Args[0]}
	nupdate.KeepInheritedFDs()

	if len(os.Args) > 1 && os.Args[1] == herdr.SlVDHelperArg {
		os.Exit(herdr.SlVDHelperMain(os.Args[2:], os.Stdin, os.Stdout))
	}
	if len(os.Args) > 1 && os.Args[1] == herdr.SlVDProbeArg {
		os.Exit(herdr.SlVDProbeMain(os.Stdout))
	}
	if len(os.Args) > 1 && os.Args[1] == "--self-test" {
		os.Exit(selfTest(os.Args[2:]))
	}

	hidden := os.Getenv("KARAS_BACKGROUND_LAUNCH") == "1" || *capture != ""
	mygo.App.SetName("Karas")
	if hidden {
		mygo.App.SetActivationPolicy(mygo.ActivationPolicyProhibited)
	} else if !mygo.App.RequestSingleInstanceLock() {
		return
	}

	dataDir := karasDataDir()
	if *dataFlag != "" {
		if abs, err := filepath.Abs(*dataFlag); err == nil {
			dataDir = abs
		} else {
			dataDir = *dataFlag
		}
	}
	_ = os.Setenv("ALMA_DATA_DIR", dataDir)
	_ = os.Setenv("KARAS_NATIVE", "1")
	app.InitMemoryPolicy()
	ui.LogSlowFrames(300 * time.Millisecond)

	a := app.New()
	app.KarasInitLocale()
	a.MenusRegisterOpenHandlers()

	var srv atomic.Pointer[embedded.Instance]
	var captureErr error

	mygo.App.WhenReady(func() {
		app.N1ProbeWindowRadius()
		opts := mygo.WindowOptions{
			Title:                "Karas",
			Width:                1280,
			Height:               820,
			MinWidth:             500,
			MinHeight:            520,
			Hidden:               hidden,
			StateKey:             "karas-main",
			TitleBarStyle:        mygo.TitleBarHidden,
			TrafficLightPosition: &mygo.Point{X: 19, Y: 21},
			HideWindowButtons:    runtime.GOOS != "darwin",
			BackgroundColor:      "light-dark(#ffffff, #1a1a1e)",
			CornerRadius:         app.VbWindowCornerRadius(),
			Vibrancy:             app.KarasInitialVibrancy(),
			Content:              ui.View(a.View),
		}
		opts.BackgroundColor = a.WindowBackground()
		win := mygo.NewWindow(opts)
		win.OnReadyToShow(func() { app.LaunchMark("first-frame") })
		a.C3SetMainWindowFactory(func() *mygo.Window {
			o := opts
			o.Hidden = false
			o.Content = ui.View(a.View)
			o.BackgroundColor = a.WindowBackground()
			return mygo.NewWindow(o)
		})
		a.Attach(win)
		a.SetupSystem()

		go func() {
			inst, err := embedded.Start(context.Background(), dataDir)
			if err != nil {
				log.Printf("karas embedded backend: %v", err)
				win.Update(func() { a.SetBackendError(err) })
				return
			}
			srv.Store(inst)
			a.Connect(inst.BaseURL)
			a.KarasStartOnAgents(*captureMatch)

			if *capture != "" {
				// Wait for Herdr snapshot + route navigation, warm one hidden frame so hdcChatView
				// mounts and starts its transcript load, then capture the settled Metal frame.
				time.Sleep(1500 * time.Millisecond)
				_, _ = win.CapturePage()
				if *captureTerminal {
					win.Update(func() { a.KarasSwitchActiveToTerminal() })
					time.Sleep(1500 * time.Millisecond)
					_, _ = win.CapturePage()
				}
				if *captureSettings != "" {
					win.Update(func() { a.KarasOpenSettings(*captureSettings) })
				}
				time.Sleep(1500 * time.Millisecond)
				_, _ = win.CapturePage()
				time.Sleep(800 * time.Millisecond)
				png, err := win.CapturePage()
				if err != nil {
					captureErr = err
				} else {
					captureErr = os.WriteFile(*capture, png, 0o600)
				}
				mygo.App.Quit()
			}
		}()
	})

	mygo.App.OnQuit(func() {
		app.LocalFlush()
		a.Close()
		app.LocalFlush()
		if inst := srv.Load(); inst != nil {
			inst.Stop()
		}
	})

	if err := mygo.App.Run(); err != nil {
		log.Println(err)
		os.Exit(1)
	}
	if captureErr != nil {
		log.Fatal(captureErr)
	}
}
