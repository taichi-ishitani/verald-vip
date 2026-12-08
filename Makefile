# Removes the build caches under this repository.
#
#   make clean    Cargo's output of every package (common, axi and the
#                 examples), the components Veryl builds with Cargo among it

CARGO ?= cargo

# Every Cargo workspace, found by its `[workspace]` table, outside what
# builds and dependencies put in the tree.
WORKSPACES := $(shell find . \( -name .git -o -name target -o -name dependencies -o -name .build \) -prune \
	-o -name Cargo.toml -exec grep -l '^\[workspace\]' {} +)

.PHONY: clean

clean:
	$(foreach w,$(WORKSPACES),$(CARGO) clean --manifest-path $(w);)
