# Keying a body

## What drives what

- A strike starts at the ground: hips lead by two or three frames, then the chest, then
  the hand. When all of them have their key at the same frame, the character looks like
  a door.
- The hit needs the whole body behind it: hips ahead, rear leg pushing, chest turned
  through. An arm that moves alone looks as if the character does not try.
- After the hit, let the hand and chest go on past it, then come back. Equal keys next
  to each other stand still, which is right for a foot on the floor and wrong for a body.
- Fast parts need few frames. A punch takes three to five from wind-up to hit, and
  its wind-up two or three times as long.

## What looked wrong before, and why

| Seen | Cause | Fix |
| --- | --- | --- |
| The clip faces another way than it should | The take turns, or began turned | `turn`, and look at the start, the middle and the end |
| An elbow or a knee snaps | The hand passes close to the shoulder, where the joint can point anywhere | Move the hand's path away, or key where the elbow points |
| A wrist folds | The hand is where the arm reaches only by folding | Move the hand, turn the chest, or `aim` it nearer to the forearm |
| Arms tangle at the end of a swing | The hands went further around than the chest | Turn the chest as far as the hands |
| A limb cannot reach its place | The target is longer away than the arm | Hips and chest go there, not the hand |
| A leg is torn straight | The step is too long for hips at that height | Lower the hips, or shorten the step |
| The rear leg drags, or the feet swap, on the way back | The feet move first | Hips first, then one low step that gathers the feet |
| A jump looks like a hop | Hips and feet rise together | Crouch deep, let the hips leave first, tuck the knees at the top |
| The rear shin folds flat in a step | The foot leaves before the hips have passed it | Keep it planted and pushing until they have, hips tall while it passes, then sink |
| The rear leg is torn straight in a lunge | The hip opens only about 28 degrees behind the body | Shorten the lunge, or lean the hips ahead |
| A hand is stuck in the thigh | A low finish over a front knee that is bent deep | Raise the hips or the finish |
| An upward cut looks weak | The arms rise over a bent front leg | Hips from about 0.7 of their standing height to all of it through the stroke, over the front foot |
| The hands collapse onto the belly after a sweep | They are pulled in as the chest stops | Turn the chest on to 90 degrees, and keep the hands low and well away from the body |
| A robot at the end | Keys that stand still | End on the take, or let hips and chest go a little past the pose, come back, and then breathe |
| A weapon arm looks frozen | The game or the keys hold it while the body moves | Let it follow the chest, and key it only for the strike |
| A person who stands looks frozen | The take hardly moves | Key a slow shift of the hips to one side and back, and let the chest rise and fall with the breath |
| The feet creep while standing | The take moves them a little | The same key for each foot in the first and the last frame of the clip |
| The fingers of a hanging hand are splayed | A grip below 0.2 | 0.2, a loose hand |
| Nothing seems to happen | The camera looks along the movement | Judge a movement ahead from the side, and a sideways one from the front |

## Hands

- A hand that opens or closes during the clip needs `left_grip` or `right_grip` in its keys.
  Close it two or three frames after the arm sets out.

## A weapon in both hands

- Name its bone in `right_holds` or `left_holds`, so that it follows that hand and
  `*_hand_aim` points the weapon itself.
- Give the other hand a `*_hand_on`, at least a hand's width from the first one, so that it
  stays on the weapon. Without a `*_holds`, key both hands at the same frames instead.
- Let a long weapon slide and lean in the fist with `*_held` when a stroke has to reach far.
- A weapon lies aslant in the fist, about 24 degrees from square to the forearm. Held
  square, it makes the wrists fold.
- When the wrists point down, move the hands and tilt the weapon instead.
- Take the hands around the shoulders at about arm's length. The straight way across passes
  close to the chest and folds both arms.
- The elbows hang from the shoulders, and the forearm rolls with the hand.
- The hit lands well ahead of the front foot, and the blade is the last thing to arrive.

A game that aims its cuts has to compute them, since a strike lasts about three frames and a
recorded one misses. Move the weapon on an arc around the shoulders and let the arms follow.
An arm that is solved from nothing in each frame flips between two answers, so start from
the last frame's, and limit how far and how fast each joint turns.
