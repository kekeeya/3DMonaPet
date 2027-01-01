# Dances

The dances a pet dances to music in music mode, in VRM Animation format
(`.vrma`). They are **not** Mona's own work: they come from the
**AIST++ Dance Motion Dataset** by Google LLC, licensed under
[Creative Commons Attribution 4.0](https://creativecommons.org/licenses/by/4.0/)
(CC BY 4.0).

- AIST++: https://google.github.io/aistplusplus_dataset/ — "The annotations
  are licensed by Google LLC under CC BY 4.0 license."
- R. Li, S. Yang, D. A. Ross, A. Kanazawa. *AI Choreographer: Music
  Conditioned 3D Dance Generation with AIST++.* ICCV 2021.
- S. Tsuchida, S. Fukayama, M. Hamasaki, M. Goto. *AIST Dance Video
  Database: Multi-genre, Multi-dancer, and Multi-camera Database for Dance
  Information Processing.* ISMIR 2019.

Only the motion is used; no music, video or images from AIST or AIST++.

## Changes made

Each file is one AIST++ basic-dance sequence (named in `index.json` as
`source`), changed as follows:

- the SMPL joint rotations carried over to the VRM humanoid's bones (SMPL's
  22 body joints; its hand ends dropped);
- turned to face the front, and its travel made to start where the dancer
  stands, the hips at a generic height;
- thinned from 60 to 30 frames a second;
- chosen for a small, big-headed pet: those whose paws go into the head or
  the body were left out.

In use, a dance is also played faster or slower to the music's tempo, may be
mirrored left for right, and its steps sideways move the pet's window.

## index.json

One entry per dance: `file`, `bpm` (the tempo it was danced to: AIST's
pieces for each style go 80 to 130 beats a minute, House 110 to 135) and
`source` (its AIST++ sequence).
