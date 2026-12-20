import select
import subprocess


def record_switch(device, tabs, before, after):
    # Record the actual compositor. Sampling screenshots in a host loop misses a short spring.
    video = device.output / f'tab-{before}-{after}.h264'
    with video.open('wb') as stream:
        recorder = subprocess.Popen([*device.adb, 'exec-out', 'screenrecord', '--output-format=h264',
                                     '--size', '540x1200', '--bit-rate', '6000000', '--time-limit', '10', '-'],
                                    stdout=subprocess.PIPE, bufsize=0)
        try:
            # Encoder startup can take longer than the entire spring. Wait for the first
            # encoded picture, not a timer or just the SPS/PPS headers.
            while stream.tell() < 1024:
                if not select.select([recorder.stdout], [], [], 15)[0]:
                    raise TimeoutError('Android did not start recording')
                chunk = recorder.stdout.read(65536)
                assert chunk, 'No initial Android frame'
                stream.write(chunk)
            device.tap(tabs[after])
            stream.write(recorder.communicate(timeout=20)[0])
            assert recorder.returncode == 0, 'screenrecord failed'
        finally:
            if recorder.poll() is None:
                recorder.kill()
                recorder.wait(timeout=5)
    start, end = tabs[before], tabs[after]
    y = round((start.top + (start.bottom - start.top) * .15) * 1200 / device.height)
    x0, x1 = [round(n.x * 540 / device.width) for n in (start, end)]
    # Scan through the selection above the icons. A cut has two endpoint states and no
    # darkened intermediate center. The title band separately detects a hard page cut.
    frames = subprocess.check_output(['ffmpeg', '-v', 'error', '-i', str(video), '-vf',
                                      f'crop=540:8:0:{y},format=gray', '-fps_mode', 'passthrough',
                                      '-f', 'rawvideo', '-'], timeout=20)
    def samples(x):
        return [sum(frames[i + x - 6:i + x + 6]) / 12 for i in range(0, len(frames), 540 * 8)]
    a, b = samples(x0), samples(x1)
    assert len(a) >= 4 and a[-1] - a[0] > 7 and b[0] - b[-1] > 7, 'Selection did not travel'
    midway = samples((x0 + x1) // 2)
    assert min(midway[1:-1]) < min(midway[0], midway[-1]) - 5, 'No intermediate selection frame'
    title = subprocess.check_output(['ffmpeg', '-v', 'error', '-i', str(video), '-vf',
                                     'crop=500:104:20:68,scale=125:26,format=gray', '-fps_mode',
                                     'passthrough', '-f', 'rawvideo', '-'], timeout=20)
    size = 125 * 26
    first, last = title[:size], title[-size:]
    changed = [i for i in range(size) if abs(first[i] - last[i]) > 45]
    assert changed, 'Page did not change'
    def between(offset):
        return sum(min(first[i], last[i]) + 8 < title[offset+i] < max(first[i], last[i]) - 8 for i in changed)
    assert max(between(i) for i in range(size, len(title)-size, size)) > len(changed) * .12, 'Page cut without a transition'
    print(f'Tab {before} -> {after}: {len(a)} frames, selection and content transitioned', flush=True)
