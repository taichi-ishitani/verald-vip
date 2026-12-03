# TODO

What is left to do, gathered from [design.md](design.md). Each item is
described, with its reasons, where it links to; this list only collects
them.

## AXI VIP

- Steps 3 to 7 ([Steps](design.md#steps)).
- The RAL adapter and predictor, once Verald has its register model
  ([The AXI VIP](design.md#the-axi-vip)).
- The protocol's assertions ([The AXI VIP](design.md#the-axi-vip)).

## Proposals to Veryl

- `resize` (moving a value between `Packed` types, truncated to a width)
  in the component SDK, beside `Packed`: every component converting
  between a generated type and one of its own needs it. Replace
  `common`'s once released
  ([Converting values](design.md#converting-values)).
