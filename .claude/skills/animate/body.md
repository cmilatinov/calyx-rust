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
| The rear leg drags on the way back | The feet move first | Hips first, then one step |
| A jump looks like a hop | Hips and feet rise together | Crouch deep, let the hips leave first, tuck the knees at the top |
| A foot lands on its toes and the clip is over | The cut ends before the weight is on it | Key the foot on the floor some frames earlier, `foot_turn` 20 degrees back, then hips over it and down 5 cm |
| The standing leg looks twisted after a kick | The body turned back and the foot did not | `foot_turn` it along with the hips |
| Two hands do not hold one grip | Each hand has its own path | Key both at the same frames, the left one 10 cm from the right one, back along the weapon |
| The body freezes after the hit | The take waits there | Hips sink a little further, then rise within ten frames, and the hands and the step back follow |
| A robot at the end | Keys that stand still | End on the take, or let hips and chest settle by a centimetre or two |
| A weapon arm looks frozen | The game or the keys hold it while the body moves | Let it follow the chest, and key it only for the strike |
| Nothing seems to happen | The camera looks along the movement | Judge a movement ahead from the side, and a sideways one from the front |
