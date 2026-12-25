# parking_lot_core as a dynamic library

This branch holds `parking_lot_core` 0.9.12 from crates.io. Its source is unchanged.
Only `crate-type = ["rlib", "dylib"]` in `Cargo.toml` is added.

`parking_lot_core` keeps the queue of sleeping threads in a static. The Calyx editor and
the project assembly it loads would each link their own copy, so a thread that sleeps in
one queue is never woken by the other side. As a dynamic library there is one copy in the
process. `docs/design/project/project-assembly.md` on `main` has the details.

`Cargo.toml` on `main` names a commit of this branch, so do not rewrite its history.
