# TODO

What is left to do, gathered from [design.md](design.md). Each item is
described, with its reasons, where it links to; this list only collects
them.

## AXI VIP

- Steps 6 and 7 ([Steps](design.md#steps)).
- The sequencers' item waiters (an item by ID from the monitor's ports),
  for sequences waiting for the bus's items ([The monitor and the master
  agent](design.md#the-monitor-and-the-master-agent)).
- The RAL adapter and predictor, once Verald has its register model
  ([The AXI VIP](design.md#the-axi-vip)).
- The protocol's assertions ([The AXI VIP](design.md#the-axi-vip)).

## Proposals to Veryl

- `resize` (moving a value between `Packed` types, truncated to a width)
  in the component SDK, beside `Packed`: every component converting
  between a generated type and one of its own needs it. Replace
  `common`'s once released
  ([Converting values](design.md#converting-values)).
- A reset member of an interface declared `reset_async_low`, assigned
  from `$tb::reset_gen`, fired no `on_reset` in Veryl's simulator, while
  one declared `reset` does. Not yet reduced to a case of the simulator's
  own tests; once confirmed, report it, and declare `areset` as
  `reset_async_low` when fixed
  ([The AXI interface](design.md#the-axi-interface-and-its-widths)).
