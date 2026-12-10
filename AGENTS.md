# Working on verald-vip

VIPs for [Verald](https://github.com/taichi-ishitani/verald), the UVM-style
verification framework in Rust for Veryl, and the parts they share. The
first is an AXI4 VIP ported from
[tvip-axi](https://github.com/taichi-ishitani/tvip-axi). The design is
recorded in [docs/design.md](docs/design.md); read it, and Verald's own
`docs/design.md`, before working on the VIPs.

## How to work

- Write code comments and documents in English.
- Before changing code, explain the purpose and get the user's approval.
- The user decides where a piece of work ends.
- Record design decisions in `docs/design.md` as they are made.
- Keep [docs/todo.md](docs/todo.md), the list of what is left, in step
  with the design: add an item there when one is deferred, and remove it
  when it is done.
- Design choices follow Verald's principles (the top of its
  `docs/design.md`): a light run over convenience.

## Git

- Commit and push only when asked.
- Commit messages are one line.
- Fix a pull request by amending its commit.
- Make a new commit for each piece of work unless told to amend.

## Building and testing

- Each crate is a package of its own (`common`, `axi`,
  `examples/*`). Test with `cargo test` in each; run test, fmt
  and clippy together when verifying.
- The examples run with `veryl +nightly test` (or `make`) in their
  directory, as Verald's do until a release has veryl-lang/veryl#3815
  (`verylup install nightly` to update it), with `veryl-component` at
  the nightly's commit, the same as Verald's.
- Verald is a git dependency. To build against a local checkout, put a
  `.cargo/config.toml` (not committed) at the top of this repository:

  ```toml
  [patch."https://github.com/taichi-ishitani/verald"]
  verald = { path = "../verald/crates/verald" }
  ```

- Fetching git dependencies needs `CARGO_NET_GIT_FETCH_WITH_CLI=true`
  (git URLs are rewritten to ssh).
- `Cargo.lock` is not kept: with the local patch it would record a path.

## Related repositories

For design reference only; code is not copied from them unless the user asks.

| Repository | For |
|---|---|
| [taichi-ishitani/verald](https://github.com/taichi-ishitani/verald) | the framework |
| [taichi-ishitani/tvip-axi](https://github.com/taichi-ishitani/tvip-axi) | the AXI VIP being ported |
| [taichi-ishitani/tvip-common](https://github.com/taichi-ishitani/tvip-common) | common parts for VIPs |
| [taichi-ishitani/tue](https://github.com/taichi-ishitani/tue) | the UVM extensions tvip is built on |
| [veryl-lang/veryl](https://github.com/veryl-lang/veryl) | veryl-component (`crates/component`): `#[export]`, `import!` |
