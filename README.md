# verald-vip

Verification IPs for [Verald](https://github.com/taichi-ishitani/verald),
the UVM-style verification framework in Rust for
[Veryl](https://github.com/veryl-lang/veryl), and the parts they share.

> **Status:** in development and not released. The AXI VIP's agents and
> its example's tests work; its assertions are next. Like Verald, it needs
> Veryl with veryl-lang/veryl#3815, not merged yet: Veryl built from that
> pull request's commit (`veryl +local`), with `veryl-component` from the
> same commit.

## Contents

```
common/          verald-vip-common: delays, a sparse memory, and helpers
axi/             the AXI VIP: the Veryl project `verald_axi` and its
                 Rust crate `verald-axi`
examples/axi/    an example testbench: a master and a slave connected
examples/axi_ral/
                 Verald's register model over the VIP (AXI4-Lite)
docs/            the design notes
```

## The AXI VIP

- **Interface**: `axi_if` and `axi_pkg`, exported to Rust. Their widths
  (ID, address, data) are the project's properties, the largest by
  default, narrowed by a project taking the VIP in.
- **Master agent** (`AxiMasterAgent`): requests outstanding on every
  channel, responses matched by ID, and the protocol's methods for
  sequences (`AxiMasterSequence`: `access`, `send`, `write`, `read`) and
  for tests (`AxiMasterBfm`).
- **Slave agent** (`AxiSlaveAgent`): reactive. It answers from a memory
  that its data monitor writes, in order or out of order, with an
  outstanding limit and read interleaving. Its default sequence answers
  every request.
- **Monitor** (`AxiMonitor`): items published at each step of an access
  (address, request, response), with their events.
- **Item** (`AxiItem`): one item for the master and the slave,
  constrained by the configuration (`AxiConfig`).
- **Delays**: request and response start delays, write data and
  response beat delays, and each ready's delay, given as weighted ranges.
- **Register model** (AXI4-Lite): the master's sequencer is the front
  door of Verald's register model, and `AxiRalSubscriber` predicts a
  model from the monitor of the register block's side.
- AXI4 and AXI4-Lite.

See [docs/design.md](docs/design.md) for the design.

## Using it

A Veryl project takes the VIP in as a dependency, setting the widths it
needs:

```toml
# Veryl.toml
[dependencies]
verald_axi = { path = "../verald-vip/axi", properties = { ID_WIDTH = 8, ADDRESS_WIDTH = 32, DATA_WIDTH = 64 } }
```

Its testbench crate depends on the VIP's crates:

```toml
# Cargo.toml
[dependencies]
verald = { git = "https://github.com/taichi-ishitani/verald" }
verald-axi = { path = "../verald-vip/axi" }
verald-vip-common = { path = "../verald-vip/common" }
```

A test makes the agents with their configurations, naming the modports
the test module registers, and runs sequences on the master:

```rust
use verald::prelude::*;
use verald_axi::*;

#[component(test)]
pub struct AxiTest {
    sequencer: SequencerHandle<AxiMasterSequencer>,
}

#[component(test)]
impl Component for AxiTest {
    type Context = ();

    fn setup(_setup_context: &mut SetupContext) -> Result<(), TestError> {
        Ok(())
    }

    fn build(scope: &Scope, (): ()) -> Result<Self, TestError> {
        let master: Instance<AxiMasterAgent> = scope.create_instance(
            "master",
            AxiContext::from(AxiConfig {
                driver_if: "axi_master",
                monitor_if: "axi_master_monitor",
                ..Default::default()
            }),
        )?;
        Ok(AxiTest { sequencer: master.sequencer_handle() })
    }

    async fn run(&mut self, _run_context: &mut RunContext) -> Result<(), TestError> {
        MySequence::new().start(&self.sequencer).await
    }
}
```

```veryl
inst axi: verald_axi::axi_if;

initial {
    tb.set_modport("axi_master", axi.master);
    tb.set_modport("axi_master_monitor", axi.monitor);
    // ..
}
```

`examples/axi` is a whole testbench.

## Running the example

```
cd examples/axi
make                      # every test
make ReadyDelay           # one test
make DELAY=all WAVE=on    # every channel delayed on the bus, with a waveform
```

The `Makefile` lists the options (`SEED`, `DELAY`, `WAVE`, `ARGS`,
`VERYL`). `examples/axi_ral` runs the register model's tests the same
way (`make`, `make BitBashTest`). Fetching the git dependencies may need
`CARGO_NET_GIT_FETCH_WITH_CLI=true`.

## Development

Each crate is a package of its own (`common`, `axi`, `examples/*`):
test with `cargo test` in each. To build against a local checkout of
Verald, put a `.cargo/config.toml` (not committed) at the top of this
repository:

```toml
[patch."https://github.com/taichi-ishitani/verald"]
verald = { path = "../verald/crates/verald" }
```

## License

[MIT](LICENSE.txt)
