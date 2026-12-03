# verald-vip design notes

VIPs built on Verald, and the parts they share. This file records the
decisions made so far and the reasons behind them. The first VIP is AXI4,
ported from tvip-axi; the parts it needs from tue and tvip-common come with
it.

Status: steps 1 and 2 below. The AXI interface and its types are defined
and exported, an example testbench binds clocking blocks to them, and
`common` has its parts.

- [Layout](#layout)
- [Dependencies](#dependencies)
- [The AXI interface and its widths](#the-axi-interface-and-its-widths)
- [Parts taken from tue and tvip-common](#parts-taken-from-tue-and-tvip-common)
- [The common parts](#the-common-parts)
- [The AXI VIP](#the-axi-vip)
- [Steps](#steps)

## Layout

```
common/          verald-vip-common: parts with no interface of their own
axi/             the Veryl project `verald_axi` and its Rust crate `verald-axi`
  Veryl.toml     [properties] (the widths), [[exports]] (the crate)
  src/           Veryl and Rust side by side
examples/axi/    a testbench of the VIP (master and slave connected, later)
```

- A VIP is a Veryl project with its Rust crate as an `[[exports]]`
  package, as Verald's `examples/regblock/vip`: a project using the VIP
  takes it in as a Veryl dependency, and its testbench depends on the
  crate.
- The Veryl sources and the Rust sources share `src/`: the VIP is only
  ever taken in as a dependency, so the SystemVerilog generated from it
  lands in the project taking it in, never beside the sources.
- An example has the same layout: its testbench's crate is the project's
  one component (`[[components]] path = "."`), its Rust and Veryl sources
  in `src/`. Veryl builds the component under `target/veryl-components`,
  apart from Cargo's own builds in the same `target/`.

## Dependencies

- The crates depend on Verald through git
  (`https://github.com/taichi-ishitani/verald`), so this repository builds
  on its own. For local development a `.cargo/config.toml` at the top of
  this repository, not committed, patches it to a checkout
  (`[patch."https://github.com/taichi-ishitani/verald"]`). Cargo looks for
  it from the directory it runs in up, so it covers every crate here,
  examples included, each being a package of its own.
- `Cargo.lock` is not kept: with the patch in effect it would record the
  path rather than the git source.

## The AXI interface and its widths

- The interface is not generic: its signals have fixed widths, the
  largest by default (ID 32 bits, address 64 bits, data 1024 bits, as
  tvip's `TVIP_AXI_MAX_*`). The widths are the project's properties
  (`$prop::ID_WIDTH`, `ADDRESS_WIDTH`, `DATA_WIDTH`), so a project taking
  the VIP in narrows them through `properties` in its `[dependencies]`.
- `axi_pkg` defines the signals' types (`id`, `address`,
  `data`, `strobe`, .., and the enums of the burst size, the burst
  type and the response) and `axi_if` declares its signals with them; both
  are `#[export]`, and the crate generates them with `import!`.
- The limits on the properties (ID 1 to 32 bits, address 1 to 64, data a
  power of two from 8 to 1024) are checked by `const` assertions in the
  crate on the generated constants, since Veryl has no check at compile
  time: a project setting one beyond them fails to build its testbench.
- Checked in the skeleton:
  - A project's override reaches the crate: Veryl writes the description
    (`veryl.types.json`) into the VIP's crate with the overridden widths,
    and `import!` generates the modports from it.
  - The interface's members are described by their widths, not by the
    alias they were declared with (`awid` is 32 bits, not `id`); only
    enums and structs keep their names.
  - The generated names: `axi_pkg::Data`, `BurstSize::BurstSize1Byte`,
    `axi_if::Master`, ...
- A project takes the VIP in once. Taken in twice with different
  properties (`project = "verald_axi"` under two names), both would write
  the one description in the VIP's crate, the last written winning, and
  the crate would be compiled once, at those widths; this is not
  supported.

### Types in the modports and in the items

The Rust type `import!` gives a signal follows its width (`u8` to `u128`,
`BigUint` beyond 128 bits), so it changes with the properties. The two are
kept apart:

| | Types |
|---|---|
| the modports (clocking blocks) | generated from `axi_pkg` / `axi_if`, at the properties' widths |
| items, `Memory`, sequences, randomization | fixed: ID `u32`, address `u64`, data `BigUint`, strobe `u128` |

- The fixed types hold the largest widths, so the VIP's own code is
  written once, whatever a project's widths.
- Values are converted only where a driver or a monitor reads or writes
  its clocking block, with `common`'s `resize` (see
  [Converting values](#converting-values)).
- Data is randomized at the largest width (`#[rand(width = 1024)]`) and
  constrained to the instance's width from its configuration
  (`data >> context.data_width == 0`), since each instance may have its
  own.

## Parts taken from tue and tvip-common

| tue / tvip-common | Here |
|---|---|
| `tvip_delay_configuration` | `common`: `DelayConfig` (min / mid / max, the weights of zero, short and long delays, picked with the component's random generator), held in a configuration as `Knob<DelayConfig>` |
| `tvip_memory` | `common`: `Memory`, sparse bytes with strobes, its byte width given at run time |
| `tvip_item_waiter` | Verald's `ItemWaiter` |
| `tvip_common_item` | not taken: tvip-axi does not use its `ipg` |
| `tvip_clock_if`, `tvip_reset_if` | not taken: the test module holds the clock and the reset |
| tue's base (configuration and status, reactive agent, param monitor, `tue_fifo`) | Verald's own (`InstanceContext`, `#[component(agent(reactive, ..))]`, the monitor's helpers, `Fifo`) |
| `tue_id_manager` and the other parts for VIPs | not needed by tvip-axi; left on Verald's list |

## The common parts

### Delays

`DelayConfig` is tvip's `tvip_delay_configuration` with the drawing its
`tvip_delay_constraint` does: a delay is zero (when `min` is 0), short
(`max(min, 1)..=mid[0]`) or long (`mid[1]..=max`), each part chosen by its
weight and a value within it uniformly; one with `max <= min` is `min`.

- tvip's `-1` for "the default" is not taken: `new(min, max)` fills the
  middle (`min + (max - min) / 2`, at least 1 when `min` is 0) and weighs
  every part 1, and `with_mid` / `with_weights` change them. Values out of
  order panic there, when the configuration is made. `Default` is a delay
  of 0, always.
- It is not randomized itself (tvip's configuration is `rand`): a test sets
  the values it wants.
- An item's delays are rand fields constrained by `delay_constraint`, a
  `#[constraint_fn]` returning nothing (its `dist!`s go into the caller's
  constraint) that takes the configuration as a `#[constant]` parameter:
  `delay_constraint(start_delay, context.start_delay);`. A test adds its
  own constraints to them with `randomize_with!`, as with tvip's inline
  constraints.
- `pick` is for the delays a driver draws itself (a ready's delay, which
  no item carries): it solves `delay_constraint` with `std_randomize!`,
  so the drawing has one definition. Verald solves a variable bound
  alone by constants without SAT, so a pick takes 2–4 µs (release); it
  draws from the seed of the component or the sequence calling it, so
  random stability holds with no generator passed in.

### The memory

`Memory` is tvip's `tvip_memory`: a sparse memory behind a bus of a byte
width given at run time, a beat `index` of a burst of `burst_size`-byte
beats from `base` starting at `(base & !(burst_size - 1)) + burst_size *
index`, its bytes on the lanes of the address modulo the bus's bytes.

- It holds the items' fixed types (address `u64`, data `BigUint`, strobe
  `u128`), so it is not generic.
- Bytes are kept in lines of 128 bytes (the widest bus's) with a mask of
  the bytes written, in a `HashMap` by line: a beat never crosses a line
  (it starts aligned to its size, at most the bus's bytes, which divide
  128), so a beat looks up one line rather than one entry per byte.
- Bytes never written read as a default: a value (0 unless set), or a
  random byte at each read (tvip's `default_data` left unknown).

### Converting values

`resize(&value, width)` moves the low `width` bits of a value from one
type to another through the component SDK's `Packed` (its `pack` into
words, its `unpack` from them), which the generated types and the items'
fixed types all implement; a narrower type truncates, as a SystemVerilog
assignment does. The width is the bus's, from `axi_pkg`'s constants. Up to
128 bits the words stay on the stack.

- A trait of `common`'s own over `u8` to `u128` and `BigUint` was set
  aside for `Packed`, which already covers them. verald-random's
  `RandValue` was not taken: it converts through `BigInt` and panics
  rather than truncates.
- The SDK, which owns `Packed`, is where it belongs; it is proposed to
  Veryl (see [todo.md](todo.md#proposals-to-veryl)).

## The AXI VIP

To be designed in detail at each step; the outline:

- The configuration and the item: see below.
- The master agent: a driver running the five channels with `join`,
  outstanding requests counted by a `Semaphore`, responses matched by ID,
  write data allowed before its address; a monitor; a sequencer; the
  access sequence; a proxy (`MasterBfm`) for tests calling write and
  read as tasks.
- The slave agent: a reactive agent, answered by a default sequence over a
  `Memory`; what tvip overrides through virtual functions
  (`get_*_delay`, ..) becomes default methods of a trait; a driver
  handling the ordering, the interleaving and the delays.
- The monitors' payload store and base are one struct used by the master's
  and the slave's (composition for tvip's inheritance).
- Later: the RAL adapter and predictor (with Verald's register model), the
  protocol's assertions.

### The configuration

`Config` (`axi/src/config.rs`) holds tvip's settings:

- `driver_if` and `monitor_if`, the paths the test module registered
  the modports under (`tb.set_modport`), in place of tvip's virtual
  interface.
- The protocol (`Axi4`, `Axi4Lite`), the widths in use (at most the
  project's properties), `max_burst_length`, `qos_range`, the response
  ordering (`InOrder`, `OutOfOrder`), outstanding responses (0: no
  limit), interleaving, the weights of the four responses.
- The delays as `Knob<DelayConfig>`, the readies at rest as `Knob<bool>`,
  so that a test changes them while it runs.

It is not randomized, unlike tvip's: a test sets the values it wants,
and `validate()` checks them as tvip's constraints do (the widths within
the project's and AXI's, AXI4-Lite's limits: data 32 or 64 bits, single
beats, no QoS, in order). The default is AXI4 at the project's widths,
bursts up to 256 beats, out of order, every response `OKAY`, no delays,
and the readies high at rest.

### The item

`Item` (`axi/src/item.rs`) is one item for the master and the slave, in
place of tvip's item and its master's and slave's variants, randomized
with the `Config` as its context (`#[randomize(context = Config)]`):

- The request: `access_type` (`Write`, `Read`), `id`, `address`,
  `burst_length` (beats, 1 to 256), `burst_size`, `burst_type`,
  `memory_type`, `protection`, `qos`, the write data and strobes.
- The response: `response` (one for a write, a beat each for a read),
  the read data.
- The delays a master or a slave drives it with: `start_delay` (before
  the address, or before the response), `write_data_delay`,
  `response_delay`, `address_ready_delay`, `write_data_ready_delay`,
  `response_ready_delay`, a beat each where they are per beat.
- `need_response`: whether the master's sequence waits for the response.

Data, strobes, responses and the per-beat delays are `Vec`s whose
lengths follow `access_type` and `burst_length`. The item names
`solve_before([access_type, burst_length], [the Vecs])`, so that Verald
fixes the two with the lengths and solves each element alone: a write or
read of 256 beats of 1024 bits takes about 10 ms (release), against 0.6
s or no solution in 10 s without it.

tvip's begin and end events and times of each channel are not in the
item yet: how they are held is decided with the monitor (step 4).

The constraints are tvip's, one named constraint each, with Verald's
`delay_constraint` for the delays. Two modes switch fields and
constraints with `rand_off` / `constraint_off`:

- `request_mode()`, for a master's sequence: the request and the
  master's delays; `need_response` softly false.
- `response_mode()`, for a slave's sequence: the response and the
  slave's delays to the request the item holds, the data for a read
  only; `need_response` softly true.

The memory type is an enum (`MemoryType`, AXI's twelve types) carrying
the cache bits: `encode` / `decode` by access, `Item::cache` /
`set_cache`. The table follows the AXI specification; tvip encodes
write-back no-allocate's `AWCACHE` as `1110`, which the specification
gives as `0111`, and is not followed there. AXI4-Lite has no cache
bits: its memory type is `DeviceNonBufferable` and `cache()` is 0.

The enums of `axi_pkg` (`BurstSize`, `BurstType`, `Response`) are made
random with `verald::random::impl_rand_enum!`, the Rust ones
(`AccessType`, `MemoryType`) with `#[derive(RandEnum)]`.

## Steps

1. The skeleton: the repository, the documents, `common` empty, the AXI
   interface and package with the crate generating them, and an example
   whose test binds clocking blocks to them. Done.
2. `common`: `DelayConfig`, `Memory`, `resize`, with unit tests. Done.
3. The AXI configuration and item. Done.
4. The monitor and the master agent.
5. The slave agent and its default sequence; the example's default test
   with a master and a slave connected.
6. Delays, out-of-order responses, interleaving; tvip-axi's sample tests
   (ready_delay, request_delay, response_delay, out_of_order_response,
   read_interleave, wvalid_preceding_awvalid) as tests or specs.
7. The assertions.
