"""Closes the hands of a figure whose fingers are spread, and checks where they end. Also checks
which way a palm looks, and that the forearm shares the twist of its hand.

usage: blender --background --python-exit-code 1 --python hands.py -- the/folder/of/clip.py
"""

import sys
from types import SimpleNamespace

sys.dont_write_bytecode = True
sys.path.insert(0, sys.argv[sys.argv.index("--") + 1])

from mathutils import Quaternion, Vector

import clip
from clip import unit

ALONG, THUMB, PALM = Vector((1, 0, 0)), Vector((0, -1, 0)), Vector((0, 0, -1))
SPREAD = {"index": -4, "middle": 0, "ring": 14, "pinky": 32}


def hand():
    """The joints of a hand as big as a person's, from the knuckle to the tip."""
    joints = {}
    for number, (word, spread) in enumerate(SPREAD.items()):
        way = Quaternion(PALM, -clip.math.radians(spread)) @ Vector((0.9, 0, -0.43))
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
        fingers={side: (bones, ALONG, THUMB, PALM) for side in clip.SIDES}, joint=names.get
    )
    turns = clip.finger_turns(figure, dict.fromkeys(clip.SIDES, grip))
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


def between_tips(spots):
    across = [spots[word][3].dot(THUMB) for word in SPREAD]
    return [a - b for a, b in zip(across, across[1:])]


for grip in (0.2, 0.5, 0.75, 1.0):
    closed = close(open_hand, grip)
    gaps = between_tips(closed)
    if grip == 0.2:
        # The fingers of a loose hand still fan out, but less than those of an open one. The
        # little finger rests beside the ring finger, but not in it.
        least = (0.025, 0.025, 0.015)
        opened = between_tips(open_hand)
        assert all(low < a < b for low, a, b in zip(least, gaps, opened)), gaps
    else:
        # The tips come together, but no finger gets into the next one.
        assert all(0.01 < gap < 0.028 for gap in gaps), f"{gaps} between the tips at {grip}"
    for word in SPREAD:
        start = closed[word][0]
        for spot in closed[word][1:]:
            assert (spot - start).dot(PALM) > 0, f"{word} bends backwards at {grip}"

# The thumb of a loose hand lies beside the index finger instead of away from it.
loose = close(open_hand, 0.2)["thumb"]
assert unit(loose[3] - loose[1]).dot(ALONG) > 0.85, loose

fist = close(open_hand, 1.0)
for word in SPREAD:
    tip = fist[word][3] - fist[word][0]
    # In the palm, which is 0.1 m long.
    assert -0.08 < tip.dot(ALONG) < -0.04 and tip.dot(PALM) < 0.02, f"{word} ends at {tip}"
# The thumb lies on the first two fingers, neither in them nor away from them.
tip, front = fist["thumb"][3], fist["middle"][1]
assert 0.01 < (tip - front).dot(PALM) < 0.03, f"{tip} before {front}"
assert abs((tip - fist["middle"][0]).dot(THUMB)) < 0.014, tip


def resting(side, right, across):
    """The figure of a hand at `side` whose arm goes along X and whose index finger is on the
    side `across`, for a character whose right side is at +X when `right` is 1."""
    out = right if side == "right" else -right
    wrist = Vector((0.6 * out, 0, 1.4))
    spots = {"hand": wrist}
    for number, word in enumerate(SPREAD):
        for n in range(3):
            along = Vector((out * (0.1 + 0.04 * n), 0, 0))
            spots[f"{word}_{n}"] = wrist + along + across * 0.027 * (1 - number)
    bones = [SimpleNamespace(name=name) for name in spots if name != "hand"]
    held = {"hand": SimpleNamespace(children_recursive=bones)}
    figure = SimpleNamespace(
        rig=SimpleNamespace(data=SimpleNamespace(bones=held)),
        bone={side + "_hand": "hand"},
        rest={side + "_hand": wrist, side + "_forearm": wrist - Vector((0.25 * out, 0, 0))},
        joint=spots.get,
    )
    return clip.Figure.fingers_of(figure, side)


# Hands that rest with the palm down have the index finger ahead, those that rest with the palm
# ahead have it on top. Neither may close to the back of the hand.
for right in (1, -1):
    for side in clip.SIDES:
        for across, palm in ((clip.AHEAD, -clip.UP), (clip.UP, clip.AHEAD)):
            found = resting(side, right, across)[3]
            assert (found - palm).length < 1e-5, f"{side} palm looks to {found}"

# The forearm takes half of a hand's twist, also where the twist passes half a circle.
figure = SimpleNamespace(along=lambda start, end: ALONG)
angles = [120, 170, 190, 200]
base = SimpleNamespace(
    turns={
        "left_forearm": clip.np.tile((1.0, 0, 0, 0), (len(angles), 1)),
        "left_hand": clip.np.array([Quaternion(ALONG, clip.math.radians(a)) for a in angles]),
    }
)
clip.share_twist(figure, base, "left")
for angle, turn in zip(angles, base.turns["left_forearm"]):
    wanted = Quaternion(ALONG, clip.math.radians(angle / 2))
    assert clip.degrees_between(Quaternion(turn), wanted) < 0.1, f"{turn} at {angle}"

# What is loose keeps moving in a loop, comes late, and is back where it began.
swing = [clip.math.cos(2 * clip.math.pi * n / 36) for n in range(37)]
late = [clip.sway(swing, clip.SWINGS[word], True) for word in ("index", "pinky")]
assert all(abs(moved[0] - moved[-1]) < 1e-6 for moved in late)
assert 0 < late[0].argmax() < late[1].argmax() < 12, [moved.argmax() for moved in late]

# A key opens or closes a hand from there on, and the other one keeps the grip of the clip.
keys = [{"frame": 20, "left_grip": 0.8}, {"frame": 10, "left_grip": 0.0, "right_grip": None}]
job = {"left_grip": 0.3, "right_grip": 0.5, "keys": keys}
closed = clip.grip(job, "left", 30)
assert [round(float(closed[frame]), 6) for frame in (0, 10, 20, 29)] == [0.3, 0, 0.8, 0.8], closed
assert 0 < closed[5] < 0.3 and 0 < closed[15] < 0.8, closed
assert all(clip.grip(job, "right", 30) == 0.5)
print("the hands close")
