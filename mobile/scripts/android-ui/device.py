import hashlib
import json
import os
import re
import socket
import subprocess
import time
from contextlib import contextmanager
from pathlib import Path
from xml.etree import ElementTree

from checks import controls

APP = 'dev.karas.app'
ROOT = Path(__file__).resolve().parents[3]


def apk_version(apk):
    xml = subprocess.check_output(['apkanalyzer', 'manifest', 'print', str(apk)], timeout=30)
    manifest = ElementTree.fromstring(xml)
    android = '{http://schemas.android.com/apk/res/android}'
    if manifest.get('package') != APP:
        raise RuntimeError(f'Expected an APK for {APP}')
    # Android checks the long version code and, on ties, the base revision code.
    return (int(manifest.get(android + 'versionCodeMajor', '0')),
            int(manifest.attrib[android + 'versionCode']),
            int(manifest.get(android + 'revisionCode', '0')))


class Device:
    def __init__(self, serial, output):
        self.adb = ['adb', '-s', serial]
        self.output = output
        if self.shell('getprop ro.kernel.qemu') != '1' or self.shell('getprop ro.build.version.sdk') != '35':
            raise RuntimeError('Select a dedicated Android 15 emulator with ANDROID_SERIAL')
        self.width, self.height = map(int, self.shell('wm size').split()[-1].split('x'))
        if self.width >= self.height:
            raise RuntimeError('Use a portrait emulator')
        if self.shell('settings get global animator_duration_scale') in ('0', '0.0'):
            raise RuntimeError('Enable system animations to measure tab transitions')

    def command(self, *args, timeout=30):
        return subprocess.check_output([*self.adb, *args], timeout=timeout)

    def shell(self, command, timeout=30):
        return self.command('shell', command, timeout=timeout).decode().strip()

    def start(self):
        self.shell(f'am start -W --activity-no-animation --user {self.user} -n {APP}/.MainActivity', timeout=90)

    def back(self):
        self.shell('input keyevent KEYCODE_BACK')

    def tap(self, node):
        self.shell(f'input tap {node.x} {node.y}')

    def snapshot(self, name):
        path = self.output / f'{name}.png'
        path.write_bytes(self.command('exec-out', 'screencap', '-p'))
        print(f'Captured {name}', flush=True)
        return path

    def wait(self, pattern, timeout=45, *, clickable=False):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            xml = self.command('exec-out', 'uiautomator', 'dump', '/dev/tty').decode()
            if '</hierarchy>' not in xml:
                time.sleep(.25)  # Android may have no root yet while changing windows.
                continue
            nodes = controls(xml)
            for node in nodes:
                if (node.clickable or not clickable) and re.search(pattern, node.label):
                    return node, nodes
        raise TimeoutError(f'No visible app control matching {pattern}')

    def keyboard(self, visible):
        end = time.monotonic() + 35
        expected = 'mInputShown=' + str(visible).lower()
        while time.monotonic() < end:
            if expected in self.shell('dumpsys input_method | grep mInputShown'):
                return
            time.sleep(.2)
        raise TimeoutError(f'Expected {expected}')

    def keyboard_top(self):
        insets = self.shell('dumpsys window | grep "type=ime frame="')
        match = re.search(r'type=ime frame=\[\d+,(\d+)\]\[\d+,\d+\].*?\bvisible=true\b', insets)
        assert match, 'Android did not publish a visible keyboard inset'
        return int(match[1])

    def press(self, pattern):
        self.tap(self.wait(pattern, clickable=True)[0])

    def installed_path(self, user):
        paths = self.shell(f'pm path --user {user} {APP}').splitlines()
        if len(paths) != 1 or not paths[0].startswith('package:'):
            raise RuntimeError('Expected a single installed APK')
        return paths[0].removeprefix('package:')

    def installed_hash(self, user):
        return self.shell('sha256sum ' + self.installed_path(user), timeout=60).split()[0]

    def installed_user(self, owner):
        # One installed user is enough to back up the code shared by all users.
        users = re.findall(r'^\s*UserInfo\{(\d+):', self.shell('pm list users'), re.MULTILINE)
        if str(owner) not in users:
            raise RuntimeError('Could not enumerate Android users')
        for user in users:
            packages = self.shell(f'pm list packages --user {user} {APP}').splitlines()
            if f'package:{APP}' in packages:
                return int(user)
        return None

    def replace(self, apk):
        output = self.command('install', '-r', '--user', str(self.user), str(apk), timeout=240)
        if b'Success' not in output:
            raise RuntimeError(output.decode())
        with apk.open('rb') as stream:
            assert hashlib.file_digest(stream, 'sha256').hexdigest() == self.installed_hash(self.user)

    @contextmanager
    def install(self, apk):
        # Updating an APK changes its code for all Android users. Restore the previous binary,
        # never clear the owner's storage, and only pair inside our ephemeral test user.
        candidate = apk_version(apk)
        owner = int(self.shell('am get-current-user'))
        installed = self.installed_user(owner)
        backup = self.output / 'previous.apk'
        if installed is not None:
            self.command('pull', self.installed_path(installed), str(backup), timeout=90)
            with backup.open('rb') as stream:
                original = hashlib.file_digest(stream, 'sha256').hexdigest()
            assert self.installed_hash(installed) == original, 'Incomplete backup'
            previous = apk_version(backup)
            if candidate != previous:
                raise RuntimeError(f'Cannot safely replace {previous} with {candidate}. Use a clean emulator.')
        created = self.shell('pm create-user --for-testing --ephemeral OrcaUI')
        if not created.startswith('Success:'):
            raise RuntimeError(created)
        self.user = int(created.split()[-1])
        try:
            self.shell(f'settings --user {self.user} put secure user_setup_complete 1')
            self.shell(f'am switch-user -w {self.user}', timeout=120)
            self.shell('input keyevent KEYCODE_WAKEUP; wm dismiss-keyguard')
            assert int(self.shell('am get-current-user')) == self.user
            # Play Services can keep unrelated broadcasts queued indefinitely after a user switch.
            deadline = time.monotonic() + 90
            while self.shell(f'am get-started-user-state {self.user}') != 'RUNNING_UNLOCKED':
                if time.monotonic() >= deadline:
                    raise TimeoutError('Test user did not unlock')
                time.sleep(.5)
            self.replace(apk)
            self.shell(f'cmd locale set-app-locales {APP} --user {self.user} --locales zh-CN')
            self.start()
            yield
        finally:
            try:
                # The installer can commit even when adb times out waiting for its response.
                if installed is not None and self.installed_hash(installed) != original:
                    self.replace(backup)
            finally:
                self.shell(f'am switch-user -w {owner}', timeout=120)
                self.shell('wm dismiss-keyguard')
                assert int(self.shell('am get-current-user')) == owner
            if installed is not None:
                assert self.installed_hash(installed) == original, 'Original APK was not restored'
                backup.unlink()
            else:
                assert self.installed_user(owner) is None, 'Unexpected persistent install'
            print('Restored emulator user and verified original package state', flush=True)


class Host:
    def __init__(self, directory):
        self.directory = directory
        self.process = None
        home = directory / 'home'
        home.mkdir()
        profile = directory / 'profile'
        self.env = {'PATH': os.environ['PATH'], 'HOME': str(home), 'KARAS_USER_DATA': str(profile),
                    'KARAS_USER_DATA_PATH': str(profile)}
        with socket.socket() as listener:
            listener.bind(('127.0.0.1', 0))
            self.port = listener.getsockname()[1]

    def start(self):
        self.process = subprocess.Popen(['node', self.directory / 'karasd.js', '--bind', '127.0.0.1',
                                         '--port', str(self.port), '--no-pairing', '--json'],
                                        env=self.env, cwd=self.directory, stdout=subprocess.DEVNULL,
                                        stderr=subprocess.DEVNULL)
        deadline = time.monotonic() + 45
        while time.monotonic() < deadline and self.process.poll() is None:
            try:
                with socket.create_connection(('127.0.0.1', self.port), timeout=1):
                    return
            except ConnectionRefusedError:
                time.sleep(.2)
        raise RuntimeError('Isolated karasd did not start')

    def pair(self, device):
        offer = subprocess.check_output(['node', self.directory / 'cli.js', 'pair', '--mobile',
                                         '--address', f'ws://10.0.2.2:{self.port}', '--json'],
                                        env=self.env, cwd=self.directory, timeout=30)
        link = json.loads(offer)['result']['pairingUrl']
        assert re.fullmatch(r'karas://pair[?#][a-zA-Z0-9_=%.-]+', link)
        # Keep the single-use link out of process listings and test artifacts.
        subprocess.run([*device.adb, 'shell'], input=(f"am start --user {device.user} -a android.intent.action.VIEW -d '{link}' {APP}\n").encode(),
                       check=True, stdout=subprocess.DEVNULL, timeout=15)

    def stop(self):
        if self.process is not None and self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=15)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(timeout=5)
