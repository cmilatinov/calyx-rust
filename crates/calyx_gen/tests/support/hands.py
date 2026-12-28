"""Closes the hands of a figure whose fingers are spread, and checks where they end.

usage: blender --background --python-exit-code 1 --python hands.py -- the/folder/of/clip.py
"""

import sys
from types import SimpleNamespace

sys.dont_write_bytecode = True
sys.path.insert(0, sys.argv[sys.argv.index("--") + 1])

from mathutils import Quaternion, Vector

import clip

ALONG, THUMB, PALM = Vector((1, 0, 0)), Vector((0, -1, 0)), Vector((0, 0, -1))
SPREAD = {"index": -4, "middle": 0, "ring": 14, "pinky": 32}


def hand():
    """The joints of a hand as big as a person's, from the knuckle to the tip."""
    joints = {}
    for number, (word, spread) in enumerate(SPREAD.items()):
        way = Quaternion(PALM, clip.math.radians(spread)) @ Vector((0.9, 0, -0.43))
        start = ALONG * 0.1 + THUMB * 0.027 * (1 - number)
        joints[word] = [start + way * 0.042 * n for n in range(4)]
    thumb = [(0.03, 0.026, 0.01), (0.05, 0.057, 0.02), (0.075, 0.09, 0.04), (0.1, 0.12, 0.06)]
    joints["thumb"] = [ALONG * a + THUMB * t + PALM * p for a, t, p in thumb]
    return joints


def close(joints, grip):
    """Where the joints are with the hand closed by `grip`."""
    names = {f"{word}{n}": spot for word, spots in joints.items() for n, spot in enumerate(spots)}
    bones = [SimpleNamespace(name=name) for name in names]
    figure = SimpleNamespace(
        fingers={side: (bones, ALONG, THUMB) for side in clip.SIDES}, joint=names.get
    )
    turns = clip.finger_turns(figure, {"left_grip": grip, "right_grip": grip})
    closed = {}
    for word, spots in joints.items():
        closed[word] = [spots[0]]
        for n in range(3):
            turn = turns[f"{word}{n}"][1]
            closed[word].append(closed[word][-1] + turn @ (spots[n + 1] - spots[n]))
    return closed


open_hand = hand()
same = close(open_hand, 0.0)
for word, spots in open_hand.items():
    assert all((a - b).length < 1e-5 for a, b in zip(spots, same[word])), word

for grip in (0.5, 0.75, 1.0):
    closed = close(open_hand, grip)
    for word in SPREAD:
        start = closed[word][0]
        for spot in closed[word][1:]:
            aside = abs((spot - start).dot(THUMB))
            assert aside < 0.001, f"{word} goes {aside} m aside at {grip}"
            assert (spot - start).dot(PALM) > 0, f"{word} bends backwards at {grip}"

fist = close(open_hand, 1.0)
for word in SPREAD:
    tip = fist[word][3] - fist[word][0]
    # In the palm, which is 0.1 m long.
    assert -0.08 < tip.dot(ALONG) < -0.04 and tip.dot(PALM) < 0.02, f"{word} ends at {tip}"
# The thumb lies on the first two fingers, neither in them nor away from them.
tip, front = fist["thumb"][3], fist["middle"][1]
assert 0.01 < (tip - front).dot(PALM) < 0.03, f"{tip} before {front}"
assert abs((tip - fist["middle"][0]).dot(THUMB)) < 0.014, tip
print("the hands close")
