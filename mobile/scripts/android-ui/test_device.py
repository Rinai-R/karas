import hashlib
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from device import APP, Device


def manifest(package=APP, code=42, major=0, revision=0):
    return (f'<manifest xmlns:android="http://schemas.android.com/apk/res/android" '
            f'package="{package}" android:versionCode="{code}" '
            f'android:versionCodeMajor="{major}" android:revisionCode="{revision}"/>')


class Emulator(Device):
    def __init__(self, output, installed):
        self.output = output
        self.installed = installed
        self.current = 0
        self.binary = b'original'
        self.mutations = []

    def shell(self, command, **kwargs):
        if command == 'am get-current-user':
            return str(self.current)
        if command == 'pm list users':
            return 'Users:\n\tUserInfo{0:Owner:4c13} running\n\tUserInfo{10:Second:400}'
        for user in (0, 10, 11):
            if command == f'pm list packages --user {user} {APP}':
                return f'package:{APP}' if user in self.installed else f'package:{APP}.dev'
            if command == f'pm path --user {user} {APP}' and user in self.installed:
                return 'package:/data/base.apk'
        if command == 'sha256sum /data/base.apk':
            return hashlib.sha256(self.binary).hexdigest() + '  /data/base.apk'
        self.mutations.append(command)
        if command.startswith('pm create-user'):
            return 'Success: created user id 11'
        if command.startswith('am switch-user'):
            self.current = int(command.split()[-1])
        if command.startswith('am get-started-user-state'):
            return 'RUNNING_UNLOCKED'
        return ''

    def command(self, operation, *args, **kwargs):
        if operation == 'pull':
            Path(args[-1]).write_bytes(self.binary)
        elif operation == 'install':
            self.mutations.append(operation)
            self.installed.add(int(args[-2]))
            self.binary = Path(args[-1]).read_bytes()
        else:
            raise AssertionError(operation)
        return b'Success'


class InstallTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.device = Emulator(Path(directory.name), {0})
        self.apk = self.device.output / 'candidate.apk'
        self.apk.write_bytes(b'candidate')
        self.candidate = manifest()
        analyzer = patch('device.subprocess.check_output', side_effect=self.describe)
        analyzer.start()
        self.addCleanup(analyzer.stop)

    def describe(self, args, **kwargs):
        return self.candidate if Path(args[-1]) == self.apk else manifest()

    def assert_refused(self):
        self.device.mutations.clear()
        with self.assertRaises(RuntimeError), self.device.install(self.apk):
            self.fail('An unsafe candidate reached the test session')
        self.assertEqual(self.device.mutations, [])
        self.assertEqual(self.device.current, 0)
        self.assertEqual(self.device.binary, b'original')

    def test_version_changes_before_user_creation(self):
        for candidate in (manifest(code=43), manifest(code=41), manifest(major=1), manifest(revision=1)):
            with self.subTest(candidate=candidate):
                self.candidate = candidate
                self.assert_refused()

    def test_upgrade_when_only_secondary_user_has_app(self):
        self.device.installed = {10}
        self.candidate = manifest(code=43)
        self.assert_refused()

    def test_unknown_user_list_fails_closed(self):
        self.device.current = 12
        with self.assertRaises(RuntimeError), self.device.install(self.apk):
            self.fail('Unverified user list')
        self.assertEqual(self.device.mutations, [])

    def test_wrong_package_even_on_empty_device(self):
        self.device.installed.clear()
        self.candidate = manifest(package=APP + '.dev')
        self.assert_refused()

    def test_equal_version_owner_install_is_restored(self):
        with self.device.install(self.apk):
            self.assertEqual(self.device.binary, b'candidate')
        self.assertEqual(self.device.binary, b'original')
        self.assertEqual(self.device.current, 0)

    def test_empty_device_preserves_owner(self):
        self.device.installed.clear()
        with self.device.install(self.apk):
            self.assertEqual(self.device.binary, b'candidate')
        self.assertNotIn(0, self.device.installed)
        self.assertEqual(self.device.current, 0)

    def test_same_version_restored_after_test_failure(self):
        self.device.installed = {10}
        with self.assertRaises(TimeoutError), self.device.install(self.apk):
            self.assertEqual(self.device.binary, b'candidate')
            raise TimeoutError('UI timeout')
        self.assertEqual(self.device.current, 0)
        self.assertEqual(self.device.binary, b'original')
        self.assertNotIn(0, self.device.installed)
