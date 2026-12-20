"""Bounds are physical pixels from Android's accessibility hierarchy."""
import re
import subprocess
from dataclasses import dataclass
from xml.etree import ElementTree


@dataclass(frozen=True)
class Control:
    label: str
    left: int
    top: int
    right: int
    bottom: int
    selected: bool
    clickable: bool

    @property
    def x(self):
        return (self.left + self.right) // 2

    @property
    def y(self):
        return (self.top + self.bottom) // 2


def controls(xml):
    root = ElementTree.fromstring(xml[:xml.index('</hierarchy>') + len('</hierarchy>')])
    result = []
    for node in root.iter('node'):
        if node.get('package') != 'dev.karas.app':
            continue
        label = node.get('content-desc') or node.get('text') or ''
        bounds = list(map(int, re.findall(r'-?\d+', node.get('bounds'))))
        if node.get('class') == 'android.widget.EditText' and not label:
            label = 'EditText'
        if label and len(bounds) == 4 and bounds[2] > bounds[0] and bounds[3] > bounds[1]:
            result.append(Control(label, *bounds, node.get('selected') == 'true',
                                  node.get('clickable') == 'true'))
    return result


def dock(nodes, width, height, selected):
    bottom = [n for n in nodes if n.y > height * .90 and n.clickable]
    tabs = sorted((n for n in bottom if re.fullmatch(r'(机器人|电脑|自动化|设置)(, \d+)?', n.label)), key=lambda n: n.x)
    assert len(tabs) == 4, f'Expected four visible tabs, found {len(tabs)}'
    assert [n.label for n in tabs[1:]] == ['电脑', '自动化', '设置'], 'Incorrect tab order'
    assert not any(('搜索' in n.label or n.left >= tabs[-1].right) and n.bottom > tabs[0].top
                   for n in bottom), 'Extra search key beside dock'
    assert abs(tabs[0].left + tabs[-1].right - width) <= 4, 'Dock is off center'
    assert max(n.y for n in tabs) - min(n.y for n in tabs) <= 2, 'Misaligned tabs'
    assert all(n.right - n.left >= width * .14 and n.bottom < height for n in tabs), 'Clipped tab'
    assert [i for i, n in enumerate(tabs) if n.selected] == [selected], 'Tab did not settle'
    return tabs


def selection(frame, width, tabs, selected):
    # Android stops encoding when the last frame is static. Sample the settled screen
    # independently of the last video frame, inside the pill and clear of the icons.
    def shade(tab):
        y = round(tab.top + (tab.bottom - tab.top) * .15)
        p = (y * width + tab.x) * 3
        return sum(frame[p-30:p+30]) / 60
    active = shade(tabs[selected])
    assert all(shade(t) - active > 7 for i, t in enumerate(tabs) if i != selected), 'Selection did not settle'


def chat_actions(actions, width):
    assert len(actions) == 2, 'Expected both session actions'
    left, right = sorted(actions, key=lambda n: n.x)
    assert left.left > width / 2 and right.right <= width * .98, 'Action outside safe edge'
    assert left.right + width * .005 <= right.left, 'Session actions overlap'
    assert abs(left.y - right.y) < width * .02, 'Session actions misaligned'
    assert all(min(n.right - n.left, n.bottom - n.top) > width * .065 for n in actions), 'Clipped control'


def rgb(image, width, height):
    frame = subprocess.check_output(['ffmpeg', '-v', 'error', '-i', str(image), '-f', 'rawvideo',
                                     '-pix_fmt', 'rgb24', '-'], timeout=12)
    assert len(frame) == width * height * 3, 'Screenshot dimensions changed'
    return frame


def canvas(frame, width, height, start, end):
    # A real seam crosses both margins and the middle. Ignore shadows, text and card edges.
    xs = [int(width * x) for x in (.006, .015, .025, .20, .37, .63, .80, .975, .985, .994)]
    for y in range(int(height * start), int(height * end)):
        row = y * width * 3
        changes = []
        for x in xs:
            p = row + x * 3
            changes.append(sum(frame[p:p+3]) - sum(frame[p-3*width:p-3*width+3]))
        # One level per channel is normal gradient quantization. A sum of five already
        # catches the slight full-width break at the middle of a loading screen.
        assert max(sum(c >= 5 for c in changes), sum(c <= -5 for c in changes)) < 8, f'Hard horizontal edge at y={y}'


def detail(frame, width, height, remove):
    canvas(frame, width, height, .043, .17)
    canvas(frame, width, height, .56, .96)
    # The original footer was an opaque, near-white rectangle. The same gentle
    # left-to-right gradient as the page must continue on both sides of Remove.
    def margin(x):
        values = []
        for y in range(remove.top, remove.bottom, 3):
            p = (y * width + int(width * x)) * 3
            values.append(sum(frame[p:p+3]))
        return sum(values) / len(values)
    left, right = margin(.02), margin(.98)
    assert max(left, right) < 3 * 250 and right - left > .5, 'Flat strip behind Remove computer'
