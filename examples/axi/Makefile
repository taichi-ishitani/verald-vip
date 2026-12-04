# Runs the example's tests one after another on Veryl's simulator, each
# named to the one test module by a runtime argument.
#
#   make                         every test (`make -k` goes on past a failure)
#   make ReadyDelay              one test
#   make SEED=5                  with a seed
#   make DELAY="WRITE_ADDRESS READ_RESPONSE"
#                                with those channels delayed on the bus
#   make DELAY=all               with every channel delayed
#   make ARGS="--runtime-arg=VERALD_LOG_LEVEL=debug"
#                                with more runtime arguments
#   make WAVE=on                 with a waveform (src/axi_test.vcd); off by
#                                default

TESTS := WriteRead RequestDelay ResponseDelay ReadyDelay \
         OutOfOrderResponse ReadInterleave WvalidPrecedingAwvalid
CHANNELS := WRITE_ADDRESS WRITE_DATA WRITE_RESPONSE READ_ADDRESS READ_RESPONSE
VERYL ?= veryl +nightly
WAVE ?= off

ifeq ($(filter $(WAVE),on off),)
$(error WAVE is on or off, not `$(WAVE)')
endif

DELAYED := $(if $(filter all,$(DELAY)),$(CHANNELS),$(DELAY))
UNKNOWN := $(filter-out $(CHANNELS),$(DELAYED))
ifneq ($(UNKNOWN),)
$(error DELAY takes all or $(CHANNELS), not `$(UNKNOWN)')
endif

.PHONY: all clean $(TESTS)

all: $(TESTS)

$(TESTS):
	$(VERYL) test $(if $(SEED),--seed $(SEED)) $(if $(filter on,$(WAVE)),--wave) \
		--runtime-arg=VERALD_TESTNAME=$@ \
		$(foreach c,$(DELAYED),--runtime-arg=$(c)_DELAY) $(ARGS)

clean:
	$(VERYL) clean
	cargo clean
