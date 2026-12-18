# verald-vip design notes

VIPs built on Verald, and the parts they share. This file records the
decisions made so far and the reasons behind them. The first VIP is AXI4,
ported from tvip-axi; the parts it needs from tue and tvip-common come with
it.

Status: steps 1 to 6 below. The AXI interface, the monitor, the master
and slave agents and their sequences work, with the delays, out-of-order
responses and interleaving, and the example runs tvip's sample tests.
Verald's register model runs over AXI4-Lite. The assertions (step 7) are
next.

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
examples/axi/    a testbench of the VIP (master and slave connected)
examples/axi_ral/ Verald's register model over the VIP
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
- The interface holds its clock and reset, `aclk: clock` and
  `areset: reset` (AXI's ACLK and ARESETn), in every modport as inputs,
  as tvip's interface takes `aclk` and `areset_n`. The test module
  connects them (`assign axi.aclk = clk; assign axi.areset = rst;`), and
  registering a modport registers them as `<name>.aclk` and
  `<name>.areset`, so an agent finds its bus's clock and reset from its
  modport's name alone and buses on different clocks need no setting.
  The reset takes the project's reset type (active low and asynchronous
  by default, as AXI's): declared `reset_async_low`, a reset assigned
  from `$tb::reset_gen` fired no `on_reset` in Veryl's simulator, while
  `reset` does.
- Beside `master`, `slave` and `monitor`, the interface has a modport
  per channel and side (`master_aw`, `slave_w`, `monitor_r`, ..; 15 in
  all). `master` and `slave` are composed of the channels' modports
  (`..same(master_aw, .., master_r)`), a channel's slave modport is its
  master's turned around (`..converse(master_aw)`, with `aclk` and
  `areset` kept inputs), and `monitor` takes every member as an input
  (`..input`). A driver or a monitor runs
  each channel in a task of its own, and each task needs a clocking block
  of its own (`join`ed tasks cannot share one `&mut`): the channel's
  modport gives its type, generated at the properties' widths like the
  others. The test module still registers the whole modports only
  (`set_modport("axi_master", axi.master)`): a modport binds its members
  by name, so a channel's clocking block binds to the whole modport
  (checked in the example: `MasterAw` bound to `axi_master`, `MonitorAw`
  to `axi_monitor`).
- A project takes the VIP in once. Taken in twice with different
  properties (`project = "verald_axi"` under two names), both would write
  the one description in the VIP's crate, the last written winning, and
  the crate would be compiled once, at those widths; this is not
  supported.

### Types in the modports and in the items

The Rust type `import!` gives a signal follows its width (`u8` to `u128`,
`bnum`'s `U256` .. beyond 128 bits), so it changes with the properties. The two are
kept apart:

| | Types |
|---|---|
| the modports (clocking blocks) | generated from `axi_pkg` / `axi_if`, at the properties' widths |
| items, `Memory`, sequences, randomization | fixed: ID `u32`, address `u64`, data `U1024`, strobe `u128` |

- The fixed types hold the largest widths, so the VIP's own code is
  written once, whatever a project's widths.
- The data is `bnum`'s `U1024` (`verald::bnum`), AXI's widest: `Copy`,
  and held inline, so a beat is sampled, stored and compared without an
  allocation; it replaced `BigUint`, which allocated for each.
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
| `tvip_clock_if`, `tvip_reset_if` | not taken: the test module makes the clock and the reset, and connects them to the interface |
| tue's base (configuration and status, reactive agent, param monitor, `tue_fifo`) | Verald's own (`InstanceContext`, `#[component(agent(reactive, ..))]`, the monitor's helpers, `Fifo`) |
| `tue_id_manager` | `common`: `IdPool`, the IDs a master gives its requests |
| the other parts for VIPs (`tue_sequence_item_dispatcher`, `tue_address_allocator`) | not needed by tvip-axi; left on Verald's list |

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

### IDs

`IdPool` is tue's `tue_id_manager`: a pool of IDs, made full
(`IdPool::new(0..16)`), from which `get().await` takes a free one, waiting
while none is, and `put(id)` gives one back. When an ID is given back (at
its request's end, at its response's, ..) is the user's to decide.

- It is a `Fifo` of the free IDs: they are taken in the order they were
  given back, and a caller waiting in `get` is woken by a `put` as a
  `Fifo`'s getter is.
- It works through `&self`, as Verald's `Fifo` does, and clones share the
  pool: a sequence's body takes IDs while the tasks it forked give them
  back.
- Its IDs are any type (`IdPool<T = u32>`); it does not check that an ID
  given back was taken.

### The memory

`Memory` is tvip's `tvip_memory`: a sparse memory behind a bus of a byte
width given at run time, a beat `index` of a burst of `burst_size`-byte
beats from `base` starting at `(base & !(burst_size - 1)) + burst_size *
index`, its bytes on the lanes of the address modulo the bus's bytes.

- It holds the items' fixed types (address `u64`, data `U1024`, strobe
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
1024 bits (the widest bus's data) the words stay on the stack.

- A trait of `common`'s own over `u8` to `u128` and `U1024` was set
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
  access sequence; a proxy (`AxiMasterBfm`) for tests calling write and
  read as tasks.
- The slave agent: a reactive agent, answered by a default sequence over a
  `Memory`; a driver handling the ordering, the interleaving and the
  delays. See below.
- The monitors' payload store and base are one struct used by the master's
  and the slave's (composition for tvip's inheritance).
- The register model's front door and subscriber, for AXI4-Lite: see
  below.
- Later: the protocol's assertions.

### The configuration

`AxiConfig` (`axi/src/config.rs`) holds tvip's settings:

- `driver_if` and `monitor_if`, the paths the test module registered
  the modports under (`tb.set_modport`), in place of tvip's virtual
  interface.
- The protocol (`Axi4`, `Axi4Lite`), the widths in use (at most the
  project's properties), `max_burst_length`, `qos_range`, the response
  ordering (`InOrder`, `OutOfOrder`), outstanding responses (0: no
  limit), interleaving, the weights of the four responses.
- The delays as `Knob<DelayConfig>`, the readies at rest as `Knob<bool>`,
  so that a test changes them while it runs.
- `default_sequence`, the slave sequencer's default sequence
  (`AxiSlaveDefaultSequence` by default).

The context (`AxiContext`) is the configuration with a `AxiStatus`, as tvip's
status: it holds the slave's `Memory`.

It is not randomized, unlike tvip's: a test sets the values it wants,
and `validate()` checks them as tvip's constraints do (the widths within
the project's and AXI's, AXI4-Lite's limits: data 32 or 64 bits, single
beats, no QoS, in order). The default is AXI4 at the project's widths,
bursts up to 256 beats, out of order, every response `OKAY`, no delays,
the readies high at rest, and a slave answering every request.

### The item

`AxiItem` (`axi/src/item.rs`) is one item for the master and the slave,
in place of tvip's item and its master's and slave's variants,
randomized with the `AxiConfig` as its context
(`#[randomize(context = AxiConfig)]`); `#[sequence_item]` makes its
handle's alias, `AxiItemHandle`. Its fields:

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

The begin and end of each channel are the item's events
(`AxiEventKind::AddressBegin`, .., `ResponseEnd`), held by its handle with
their times (Verald's item events, keyed by an enum): a sequence waits
with `item.event(AxiEventKind::ResponseEnd).wait_on().await` and reads
`item.time(..)`. As tvip's `begin_tr` / `end_tr`, `Transfer::Begin` is
triggered at the first channel's begin (the address's, or a write's data
before it) and `Transfer::End` at the response's end.

The constraints are tvip's, one named constraint each, with Verald's
`delay_constraint` for the delays. Two modes switch fields and
constraints with `rand_off` / `constraint_off`:

- `request_mode()`, for a master's sequence: the request and the
  master's delays; `need_response` softly false.
- `response_mode()`, for a slave's sequence: the response and the
  slave's delays to the request the item holds, the data for a read
  only; `need_response` softly true.

The memory type is an enum (`AxiMemoryType`, AXI's twelve types) carrying
the cache bits: `encode` / `decode` by access, `AxiItem::cache` /
`set_cache`. The table follows the AXI specification; tvip encodes
write-back no-allocate's `AWCACHE` as `1110`, which the specification
gives as `0111`, and is not followed there. AXI4-Lite has no cache
bits: its memory type is `DeviceNonBufferable` and `cache()` is 0.

The enums of `axi_pkg` (`BurstSize`, `BurstType`, `Response`) are made
random with `verald::random::impl_rand_enum!`, the Rust ones
(`AxiAccessType`, `AxiMemoryType`) with `#[derive(RandEnum)]`. The
former are used by aliases (`AxiBurstSize`, `AxiBurstType`,
`AxiResponse`), named as the VIP's other types.

The VIP's types are prefixed with `Axi` (`AxiItem`, `AxiConfig`,
`AxiMasterAgent`, ..), so that a test using several VIPs, or Verald's
own types (`ItemHandle`), meets no clash of names.

### The monitor and the master agent

The monitor and the master's driver are each one component for the write
and the read sides (tvip has a write and a read monitor, and a write and a
read sub-driver): one set of ports, nothing for the agent to merge, and
the sides share their code through traits over the channels' clocking
blocks (`channel.rs`) rather than through a flag and virtual functions.

- Each runs the five channels in threads of their own, each on
  its channel's clocking block (`master_aw` .. `master_r`, or
  `monitor_aw` .. `monitor_r`), bound to the agent's modport
  (`driver_if`, `monitor_if`) with the bus's clock and reset
  (`<path>.aclk`, `<path>.areset`). The threads never end, so they are
  forked (`fork_scope`, `scope.fork`: SV's `fork .. join_none`) rather
  than joined, and the scope dropped at a reset drops them. They return
  `Result<(), TestError>`, as every forked task does, and `run` returns
  the scope's result: a thread's error (the driver's port unconnected)
  ends `run` with it. The threads share their queues through `&` (a
  `Fifo`, or a `RefCell` borrowed within one step).
- A driver's channel traits drive a value at once (`drive_request`,
  `drive_beat` end with the clocking block's `drive`): a thread lowering
  its valid and then waiting for its next item, not for an edge, would
  otherwise leave the valid high until its next tick.
- The drivers and the monitor follow the bus's reset
  (`scope.reset("<path>.areset")`): at its assertion their `run`s stop and
  their `reset` hooks empty the queues, end the items in flight
  (`Transfer::End`), and bring the driver's valids low and readies to
  rest. An item in flight asking for its response has it dropped
  (`drop_response`): its sequence's `get_response` (and `access`)
  returns an error, where tvip's waits on. The items not yet taken stay
  in the sequencer, driven after the reset.
- The responses are matched to the requests by ID, the oldest first
  (`payload.rs`, tvip's payload store); a burst's beats may be
  interleaved with others of other IDs. A response of no request is a
  warning.

The monitor (`monitor.rs`) publishes each item, its `item_port` being the
agent's analysis port, on ports as tvip's: `request_port` at an address's
begin (the requests a slave agent answers, its `#[request_port]`),
`address_item_port` at its acceptance, `request_item_port` at a request's
end (its address and a write's data), `response_item_port` and
`item_port` at the response's end. A
write's data may come before its address: the items wait in two queues,
those whose address came first and those whose data did.

The master's driver (`master_agent.rs`) takes the items as they come
(`get_next_item` and `item_done` at once, tvip's `get`), so several are
outstanding, and hands each to the address queue, a write's to the write
data queue, and to the responses awaited. Each address after its start
delay, each data beat after its delay; a response's ready follows the
item's ready delays: at rest high (`default_bready` / `default_rready`),
it goes low for the delay after each beat, at rest low, high for one beat
after the delay. An item asking for its response (`need_response`) gets
it back with `put_response` at its response's end.

The sequencer is `AxiMasterSequencer`, the agent `AxiMasterAgent` (a monitor,
and when `active` a sequencer and a driver; `AxiConfig::active`, true by
default). tvip's sequencers also take the monitor's ports into item
waiters (an item by ID), for sequences waiting for the bus's items; the
slave takes its requests through the reactive agent's request FIFO
instead, and the waiters are left for later.

The drivers take no item until the first reset has ended (a component
following a reset runs from its first release), as tvip's wait for
`areset_n`'s rising edge: a test may start its traffic at once, and its
items wait in the sequencer. A bus whose reset never asserts is never
driven.

### The master's sequences

`master_sequence.rs`: the base `AxiMasterSeqBase`, the protocol's methods in
`AxiMasterSequence` (for any sequence on the sequencer), and `AxiMasterBfm`, the
proxy a test calls them on:

- `access(item)`: sends a request (randomized in `request_mode`) with
  `need_response` and returns its response, as tvip's access sequence.
- `send(item)`: sends a request without waiting, and returns its handle,
  into which the driver puts the response; its end is `Transfer::End`
  (`item.end_event().wait_on().await`).
- `write(address, data)` and `read(address, beats)`: an incrementing burst
  of full-width beats, every byte written, the rest (ID, delays, ..)
  random under the configuration.

### The slave agent

`AxiSlaveAgent` (`slave_agent.rs`) is a reactive agent (`#[component(agent(
reactive, ..))]`) over the same `AxiMonitor`: the monitor's requests, at
their addresses' begin, go to `AxiSlaveSequencer`'s request FIFO, and a
sequence answers each.

- The sequencer's item is the request's `AxiItemHandle` itself (its
  `item` and `request` are both the handle): a sequence takes the
  monitor's item (`get_request`), randomizes the response in it
  (`response_mode`, no borrow held across an `.await`) and sends the
  same handle to the driver. The driver, the monitor and the sequence
  share one item, whose events are the monitor's: the driver triggers
  none.
- The slave's protocol is `AxiSlaveSequence` (on `AxiSlaveSeqBase`):
  `randomize_response`, `read_memory` (a read's beats that the memory
  holds, the others keeping their random data) and `respond`.
  `AxiSlaveDefaultSequence` does the three for each request; tvip's virtual
  hooks (`get_response_status`, the delays, ..) have no counterpart: a
  test wanting other answers writes its own sequence with the trait's
  methods, or sets the configuration.
- The agent's `build` adds a data monitor (`AxiSlaveDataMonitor`,
  tvip's slave data monitor), a passive subscriber on the monitor's
  `request_item_port`: it makes the memory at its build at the
  configuration's data width, unless the test set one in the status, and
  writes into it each write at its request's end. The monitor gives the
  reads too, which it skips (tvip's is connected to its write monitor
  alone).

The driver (`AxiSlaveDriver`) takes the items as they come, as the master's,
and runs eight threads:

- Three ready threads (AW, W, AR), from queues of the items' ready
  delays in order: at rest high, the ready goes low for the delay after a
  valid; at rest low, high for one cycle after the delay. A valid seen
  before its item's delay has come draws one from the configuration, and
  that item's delay is skipped when it comes (tvip's).
- Two start delay threads (write, read), one each rather than one per
  item as tvip's: the items wait in a queue per response queue (their ID
  out of order, one queue in order), and each counts its delay down, an
  edge at a time from its request's end (address, and a write's data),
  at once with the others. A queue's first starts when its delay is out,
  and the next as soon as it is first with its delay out, so the
  responses keep their queue's order: a response starts at its request's
  end plus its delay, or at the start of the one before it, the later.
  tvip counts a queue's delays one after another (the next begins when
  the one before has started), which piles the delays up behind each
  other; the start delay stands for the slave's work on a request (a
  memory's read), which a slave does for its requests in parallel. No
  allocation per item, and the work per edge is the items waiting.
- Two response threads (B, R), as tvip's: the first of each queue becomes
  active within the outstanding limit; one active response is chosen
  (out of order, each in turn at even odds; in order, the oldest) and
  drives all its remaining beats, or with interleaving a random number
  within the configuration's sizes, each after its delay.

At a reset the queues are emptied (the monitor ends the items), the
readies at rest and the valids low. An item the sequence sends after a
reset ended it is dropped.

### The example

`examples/axi` follows tvip's sample. The test module has two buses, the
master agent's and the slave agent's, joined by `axi_delay`, a port of
tvip's sample delay: each channel through 8 register stages when
enabled, straight through otherwise. The test module reads which
channels are delayed from runtime arguments, one flag each
(`WRITE_ADDRESS_DELAY`, `WRITE_DATA_DELAY`, `WRITE_RESPONSE_DELAY`,
`READ_ADDRESS_DELAY`, `READ_RESPONSE_DELAY`, as tvip's plusargs), with
`$tb::runtime_args`. Its `Makefile` runs the tests one after another, or
one by name, with the delayed channels (`DELAY`, or `all`), a seed
(`SEED`) and a waveform (`WAVE=on`/`off`), as Verald's regblock example.

One test, `AxiTest`, starts `WriteReadSequence`, tvip's sample sequence:
20 writes then their reads; 20 writes and reads back in parallel by
`access`; the same by items, half asking for their responses and half
waiting for their ends. Each parallel access is a child sequence,
`WriteReadAccess`, started from the parent on the same sequencer, with a
region of its own (the address's top 16 bits). The bytes a write's
strobes wrote are compared with those read, and a mismatch is reported
by the sequence itself, through the `RunContext` its `body` is given.
The example drives the master by sequences and items only, not by
`AxiMasterBfm`. Its variations are specs, registered as tests and chosen at
run time (`VERALD_TESTNAME`), as tvip's tests are its configuration's
switches:

| Test | Spec |
|---|---|
| `WriteRead` | none: in order, no delays |
| `RequestDelay` | the master's start and write data delays |
| `ResponseDelay` | the slave's start and beat delays |
| `ReadyDelay` | the readies' delays, both sides |
| `OutOfOrderResponse` | out-of-order responses, 2 to 5 outstanding |
| `ReadInterleave` | the same, read responses interleaved |
| `WvalidPrecedingAwvalid` | `ReadyDelay`'s, bursts of at most 8 beats, the master's start delay 8 to 16 |

tvip's `wvalid_preceding_awvalid` holds the write address back on the
bus (`WRITE_ADDRESS_DELAY`), which brings the data first only after an
idle bus: the addresses run ahead of long bursts' data, so only a few of
the 60 writes had their data first, hardly more with 32 stages. The
master's own pace does it for every write instead: an address every 8 to
16 cycles, against bursts of at most 8 beats, keeps the data ahead (every
write, with or without the bus's delay). The delays are tvip's sample's:
0 to 10 cycles, zero, short and long weighted 6, 3 and 1; the slave
answers with each response by tvip's weights (6, 2, 1, 1).

### The register model

`axi/src/ral.rs` supports Verald's register model, for AXI4-Lite only: an
access is single beats, so neither side splits or assembles bursts.
Either side used with AXI4 is an error (the front door's at its first
access, the subscriber's at its build).

- The front door is `RalFrontdoor` on `AxiMasterSequencer`: each access
  through `AxiMasterBfm`, a beat per bus word the register covers
  (`beats`, of the register's bytes or the bus's, the fewer). A register
  narrower than the bus is on the lanes of its address (a 32-bit
  register at 0x4 of a 64-bit bus on lanes 4 to 7), and a write's
  strobes are its bytes alone, so a register sharing a bus word with
  another does not write it (`write`, every byte written, is not used).
  A beat crossing a bus word is an error. A response of SLVERR or DECERR
  is the access's error response.
- The subscriber is `AxiRalSubscriber<M>` (Verald's `#[ral_subscriber]`),
  on the analysis port (an item at its response's end) of the agent on
  the register block's side, in that agent's context: what the register
  block received, which a master's side may not see alone (a bus between
  them, other masters). An item is one `RalObserved`: the bytes from
  its address to the end of its bus word, a write's enabled by its
  strobes. It follows the bus's reset (`<monitor_if>.areset`).

`examples/axi_ral` connects a master and a slave on one AXI4-Lite bus,
the slave's memory standing for a register block. Its tests are a model's
accesses (`RalTest`) and Verald's built-in sequences (`HwResetTest`,
`BitBashTest`); the subscriber checks every read (`ReadCheck::On`). The
memory is loaded with the registers' reset values at the build, from the
model's registers (`model.regs()`), as a design's reset would: the slave's
default sequence answers a read of bytes never written with random data.

## Steps

1. The skeleton: the repository, the documents, `common` empty, the AXI
   interface and package with the crate generating them, and an example
   whose test binds clocking blocks to them. Done.
2. `common`: `DelayConfig`, `Memory`, `resize`, with unit tests. Done.
3. The AXI configuration and item. Done.
4. The monitor and the master agent. Done.
5. The slave agent and its default sequence; the example's test with a
   master and a slave connected, writing and reading back. Done.
6. Delays, out-of-order responses, interleaving; tvip-axi's sample tests
   (ready_delay, request_delay, response_delay, out_of_order_response,
   read_interleave, wvalid_preceding_awvalid) as specs. Done.
7. The assertions.
