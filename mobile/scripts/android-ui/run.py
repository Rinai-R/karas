"""pnpm -C mobile e2e:android [--apk /path/to/release.apk]

Use an unlocked, portrait Android 15 AVD with secondary users, system motion and a light
system theme. Requires Python 3.11+, adb, apkanalyzer (Android SDK command-line tools),
ffmpeg, Node and installed workspace dependencies. If any user has the app installed,
use a single APK with matching version and revision codes or a clean emulator.
The test uses a temporary OS user, a loopback-only desktop, and Chinese app labels.
"""
import argparse
import os
import subprocess
from datetime import datetime
from pathlib import Path
from tempfile import TemporaryDirectory

from checks import canvas, chat_actions, detail, dock, rgb, selection
from device import ROOT, Device, Host
from motion import record_switch


def test(device, host):
    width, height = device.width, device.height

    def open_composer(name):
        pattern = '^EditText$|随心输入|输入消息'
        composer, _ = device.wait(pattern, timeout=150, clickable=True)
        device.tap(composer)
        device.keyboard(True)
        # The input service reports shown before the keyboard finishes sliding in.
        focused, _ = device.wait(pattern, clickable=True)
        top = device.keyboard_top()
        device.snapshot(name)
        assert focused.bottom <= top, f'Composer ends at {focused.bottom}, keyboard starts at {top}'
        print(f'{name}: composer bottom {focused.bottom}, keyboard top {top}', flush=True)

    def check_tabs(index, name):
        _, nodes = device.wait('^设置$')
        tabs = dock(nodes, width, height, index)
        assert any(n.top < height * .24 and n.label == ['Karas', '电脑', '自动化', '设置'][index] for n in nodes), f'Wrong page for tab {index}'
        frame = rgb(device.snapshot(name), width, height)
        canvas(frame, width, height, .16, .87)
        selection(frame, width, tabs, index)
        return tabs

    device.wait('^添加电脑$')
    check_tabs(0, 'welcome')
    device.press('^添加电脑$')
    device.wait('^远程配对')
    device.snapshot('add-computer')
    device.press('^局域网直连')
    device.wait('直连配对码|粘贴.*配对码|仅限直连')
    device.snapshot('pair-direct')
    device.press('^返回$')
    device.wait('^添加电脑$')
    host.pair(device)
    device.wait('确认一致并配对')
    device.snapshot('pair-confirm')
    device.press('确认一致并配对')
    device.press('暂不启用通知')
    remove, _ = device.wait('^移除电脑$')
    detail(rgb(device.snapshot('detail'), width, height), width, height, remove)
    device.back()
    device.wait('^添加电脑$')
    tabs = check_tabs(1, 'computers')
    for current, target, name in [(1, 2, 'automations'), (2, 3, 'settings'), (3, 0, 'home'), (0, 1, 'return'), (1, 0, 'bots')]:
        record_switch(device, tabs, current, target)
        tabs = check_tabs(target, name)

    # Create through the owner UI. This opens the pushed session, distinct from embedded Home.
    create, _ = device.wait('^新建机器人(或群组)?$', clickable=True)
    device.tap(create)
    if create.label.endswith('或群组'):
        device.press('^新建机器人$')
    device.press('命名$|^EditText$')
    device.keyboard(True)
    # Use digits so a Chinese IME commits the name instead of composing pinyin.
    name = '42'
    device.shell(f'input text {name}')
    device.wait(f'^{name}$')
    device.back()
    device.keyboard(False)
    device.press('^创建$')
    _, nodes = device.wait('个标签页', timeout=150)
    actions = [n for n in nodes if n.y < height * .15 and ('标签页' in n.label or n.label.startswith('事项'))]
    chat_actions(actions, width)
    canvas(rgb(device.snapshot('chat'), width, height), width, height, .043, .14)
    device.tap(next(action for action in actions if action.label.startswith('事项')))
    device.wait('待确认|待处理|新建事项|全部事项|暂无事项|没有事项')
    device.snapshot('items')
    device.back()
    device.wait('个标签页')
    open_composer('keyboard')
    host.stop()
    device.keyboard(False)
    _, nodes = device.wait('^设置$')
    assert any('重新连接' in n.label or '连接已断开' in n.label for n in nodes), 'No outage notice'
    offline = dock(nodes, width, height, 0)
    assert [(t.x, t.y) for t in offline] == [(t.x, t.y) for t in tabs], 'Reconnecting moved the dock'
    device.snapshot('reconnecting')
    device.shell('input keyevent KEYCODE_HOME')
    device.start()
    _, nodes = device.wait('^设置$')
    device.tap(dock(nodes, width, height, 0)[1])
    device.wait('^添加电脑$')
    tabs = check_tabs(1, 'offline-computers')
    device.tap(tabs[3])
    tabs = check_tabs(3, 'offline-settings')
    device.tap(tabs[0])
    _, nodes = device.wait('^设置$')
    dock(nodes, width, height, 0)
    device.snapshot('offline-home')
    host.start()
    device.wait(f'^{name}, (空闲|运行中|.*待确认)', timeout=120)
    device.wait('^工作空间$')
    device.snapshot('connected')
    device.press(f'^{name},')
    device.wait('^切换 Bot$')
    device.snapshot('bot-picker')
    device.press('^关闭$')
    device.press('^工作空间$')
    device.wait('筛选 Worker|搜索话题和 Worker')
    device.snapshot('workspace')
    device.back()
    device.wait('^更多操作$')
    device.snapshot('home-chat')
    open_composer('home-keyboard')
    host.stop()
    device.keyboard(False)
    device.wait('重新连接|已断开|离线')
    _, nodes = device.wait('^设置$')
    device.snapshot('home-reconnecting')
    dock(nodes, width, height, 0)
    # A cached desktop page can retain focus. Refocus the offline composer to
    # exercise that state even when the current page dismissed it on disconnect.
    open_composer('home-offline-keyboard')
    device.shell('input text 73628')
    _, nodes = device.wait('73628')
    tabs = dock(nodes, width, device.keyboard_top(), 0)
    device.tap(tabs[1])
    device.wait('^添加电脑$')
    device.snapshot('home-offline-computers')
    device.press('^机器人$')
    device.wait('73628')
    device.shell('input keyevent KEYCODE_HOME')
    device.start()
    device.wait('73628')
    device.press('^工作空间$')
    device.wait('无法连接到')
    device.snapshot('home-offline-workspace')
    device.press('^(OK|确定)$')
    device.press('73628')
    device.keyboard(True)
    _, nodes = device.wait('^设置$', clickable=True)
    device.tap(dock(nodes, width, device.keyboard_top(), 0)[3])
    device.wait('^故障排查$')
    device.snapshot('home-offline-settings')
    device.press('^机器人$')
    device.wait('73628')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--apk', type=Path, default=ROOT / 'mobile/android/app/build/outputs/apk/release/app-release.apk')
    parser.add_argument('--serial', default=os.environ.get('ANDROID_SERIAL'))
    args = parser.parse_args()
    if not __debug__:
        parser.error('Python assertions must be enabled')
    if not args.apk.is_file():
        parser.error('Build a Release APK first or supply --apk')
    serial = args.serial or subprocess.check_output(['adb', 'get-serialno'], text=True, timeout=10).strip()
    output = ROOT / 'out/android-ui' / datetime.now().strftime('%Y%m%d-%H%M%S')
    output.mkdir(parents=True)
    print(f'Evidence: {output}', flush=True)
    device = Device(serial, output)
    with TemporaryDirectory(dir=ROOT / 'out', prefix='android-host-') as tmp:
        subprocess.run(['node', 'mobile/scripts/android-ui/runtime.mjs', tmp], cwd=ROOT, check=True, timeout=300)
        host = Host(Path(tmp))
        try:
            host.start()
            with device.install(args.apk.resolve()):
                try:
                    test(device, host)
                except Exception:
                    device.snapshot('failure')
                    raise
        finally:
            host.stop()
    print('Android UI checks passed')


if __name__ == '__main__':
    main()
