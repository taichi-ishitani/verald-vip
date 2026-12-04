//! The monitor of an AXI bus, as tvip's write and read monitors in one.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::convert::Infallible;

use verald::prelude::*;
use verald::tb::runtime::{fork_scope, run_with_reset};
use veryl_component::num_bigint::BigUint;

use crate::axi_if;
use crate::channel::{
    AddressSample, ResponseSample, WriteDataSample, address_sample, channel, read_response_sample,
    write_data_sample, write_response_sample,
};
use crate::config::{AxiConfig, AxiContext};
use crate::item::{
    AxiAccessType, AxiEventKind, AxiItem, AxiItemHandle, begin_address, begin_response,
    begin_write_data, end_address, end_response, end_write_data, request_ended,
};
use crate::payload::{ResponseStore, end_unfinished};

#[clocking]
struct AwCb {
    #[clock]
    aclk: Clock,
    #[modport]
    axi: axi_if::MonitorAw,
}

#[clocking]
struct WCb {
    #[clock]
    aclk: Clock,
    #[modport]
    axi: axi_if::MonitorW,
}

#[clocking]
struct BCb {
    #[clock]
    aclk: Clock,
    #[modport]
    axi: axi_if::MonitorB,
}

#[clocking]
struct ArCb {
    #[clock]
    aclk: Clock,
    #[modport]
    axi: axi_if::MonitorAr,
}

#[clocking]
struct RCb {
    #[clock]
    aclk: Clock,
    #[modport]
    axi: axi_if::MonitorR,
}

channel!(AwCb, WCb, BCb, ArCb, RCb);
address_sample!(
    AwCb,
    AxiAccessType::Write,
    awvalid,
    awready,
    awid,
    awaddr,
    awlen,
    awsize,
    awburst,
    awcache,
    awprot,
    awqos
);
address_sample!(
    ArCb,
    AxiAccessType::Read,
    arvalid,
    arready,
    arid,
    araddr,
    arlen,
    arsize,
    arburst,
    arcache,
    arprot,
    arqos
);
write_data_sample!(WCb);
write_response_sample!(BCb);
read_response_sample!(RCb);

/// The monitor's ports, which its threads share.
pub(crate) struct Ports {
    /// Each request at its address's begin, for a slave's sequencer to
    /// answer.
    pub begin: AnalysisPort<AxiItemHandle>,
    /// Each request at its address's acceptance.
    pub address: AnalysisPort<AxiItemHandle>,
    /// Each request at its end: its address's acceptance, and a write's
    /// last data.
    pub request: AnalysisPort<AxiItemHandle>,
    /// Each item at its response's end.
    pub response: AnalysisPort<AxiItemHandle>,
    /// Each item, whole, at its response's end.
    pub item: AnalysisPort<AxiItemHandle>,
}

/// The items between the channels.
#[derive(Default)]
struct Stores {
    /// Writes whose address came before their data, and whose data came
    /// before their address.
    address_first: RefCell<VecDeque<AxiItemHandle>>,
    data_first: RefCell<VecDeque<AxiItemHandle>>,
    /// Requests waiting for their responses.
    write_responses: ResponseStore,
    read_responses: ResponseStore,
}

impl Stores {
    fn responses(&self, access: AxiAccessType) -> &ResponseStore {
        match access {
            AxiAccessType::Write => &self.write_responses,
            AxiAccessType::Read => &self.read_responses,
        }
    }

    fn clear(&self) {
        for queue in [&self.address_first, &self.data_first] {
            for item in queue.borrow_mut().drain(..) {
                end_unfinished(&item);
            }
        }
        self.write_responses.clear();
        self.read_responses.clear();
    }
}

/// Watches the five channels, each in a thread of its own, and publishes
/// the items it puts together: on `request_port` (a slave agent's requests)
/// at an address's begin, `address_item_port` at its acceptance,
/// `request_item_port` at a request's end, `response_item_port` and
/// `item_port` (the agent's analysis port) at a response's end. Writes
/// whose data comes before their address are taken. The items' events
/// (`AxiEventKind`, `Transfer`) are triggered as the channels go.
#[component(monitor)]
pub struct AxiMonitor {
    #[context]
    context: AxiContext,
    #[analysis_port]
    item_port: AnalysisPort<AxiItemHandle>,
    #[request_port]
    request_port: AnalysisPort<AxiItemHandle>,
    ports: Ports,
    areset: Reset,
    aw: AwCb,
    w: WCb,
    b: BCb,
    ar: ArCb,
    r: RCb,
    stores: Stores,
}

#[component(monitor)]
impl Component for AxiMonitor {
    type Context = AxiContext;

    fn build(scope: &Scope, context: AxiContext) -> Result<Self, TestError> {
        let path = context.config().monitor_if;
        let aclk = format!("{path}.aclk");
        let aclk = Some(aclk.as_str());
        let axi = Some(path);
        let item_port = AnalysisPort::new();
        let request_port = AnalysisPort::new();
        Ok(AxiMonitor {
            ports: Ports {
                begin: request_port.clone(),
                address: AnalysisPort::new(),
                request: AnalysisPort::new(),
                response: AnalysisPort::new(),
                item: item_port.clone(),
            },
            item_port,
            request_port,
            areset: scope.reset(&format!("{path}.areset"))?,
            aw: scope.clocking_with(AwCbPaths {
                aclk,
                axi,
                ..Default::default()
            })?,
            w: scope.clocking_with(WCbPaths {
                aclk,
                axi,
                ..Default::default()
            })?,
            b: scope.clocking_with(BCbPaths {
                aclk,
                axi,
                ..Default::default()
            })?,
            ar: scope.clocking_with(ArCbPaths {
                aclk,
                axi,
                ..Default::default()
            })?,
            r: scope.clocking_with(RCbPaths {
                aclk,
                axi,
                ..Default::default()
            })?,
            stores: Stores::default(),
            context,
        })
    }

    async fn run(&mut self, run_context: &mut RunContext) -> Result<(), TestError> {
        let run_context: &RunContext = run_context;
        let areset = self.areset;
        let never: Result<Infallible, TestError> = run_with_reset(
            areset,
            self,
            |m| m.stores.clear(),
            async |m| {
                let config = m.context.config();
                fork_scope(async |scope| {
                    scope.fork(address_thread(&mut m.aw, config, &m.stores, &m.ports));
                    scope.fork(write_data_thread(&mut m.w, config, &m.stores, &m.ports));
                    scope.fork(response_thread(
                        &mut m.b,
                        config,
                        &m.stores,
                        &m.ports,
                        run_context,
                    ));
                    scope.fork(address_thread(&mut m.ar, config, &m.stores, &m.ports));
                    scope.fork(response_thread(
                        &mut m.r,
                        config,
                        &m.stores,
                        &m.ports,
                        run_context,
                    ));
                })
                .await;
                unreachable!("the channels' threads never end")
            },
        )
        .await;
        never.map(|_| ())
    }
}

impl AxiMonitor {
    /// The port publishing each request at its address's acceptance.
    pub fn address_item_port(&self) -> AnalysisPort<AxiItemHandle> {
        self.ports.address.clone()
    }

    /// The port publishing each request at its end.
    pub fn request_item_port(&self) -> AnalysisPort<AxiItemHandle> {
        self.ports.request.clone()
    }

    /// The port publishing each item at its response's end.
    pub fn response_item_port(&self) -> AnalysisPort<AxiItemHandle> {
        self.ports.response.clone()
    }
}

/// An address channel: an item for each request, the write's item its data
/// began if it came first.
async fn address_thread<C: AddressSample>(
    cb: &mut C,
    config: &AxiConfig,
    stores: &Stores,
    ports: &Ports,
) {
    let write = C::ACCESS == AxiAccessType::Write;
    loop {
        cb.wait_valid().await;
        let first = if write {
            stores.data_first.borrow_mut().pop_front()
        } else {
            None
        };
        let item = first.unwrap_or_else(|| {
            let item = AxiItem::default().into_handle();
            if write {
                stores.address_first.borrow_mut().push_back(item.clone());
            }
            item
        });
        cb.sample(&mut item.borrow_mut(), config);
        begin_address(&item);
        stores.responses(C::ACCESS).push(item.clone());
        ports.begin.write(&item);
        cb.wait_ready().await;
        end_address(&item);
        ports.address.write(&item);
        if request_ended(&item) {
            ports.request.write(&item);
        }
    }
}

/// The write data channel: each burst into its write's item, the one whose
/// address came first or a new one.
async fn write_data_thread<C: WriteDataSample>(
    cb: &mut C,
    config: &AxiConfig,
    stores: &Stores,
    ports: &Ports,
) {
    let mut current: Option<(AxiItemHandle, Vec<BigUint>, Vec<u128>)> = None;
    loop {
        cb.wait_valid().await;
        if current.is_none() {
            let item = stores
                .address_first
                .borrow_mut()
                .pop_front()
                .unwrap_or_else(|| {
                    let item = AxiItem::default().into_handle();
                    stores.data_first.borrow_mut().push_back(item.clone());
                    item
                });
            begin_write_data(&item);
            current = Some((item, Vec::new(), Vec::new()));
        }
        cb.wait_ready().await;
        let (_, data, strobe) = current.as_mut().expect("set above");
        let (beat_data, beat_strobe) = cb.sample();
        data.push(beat_data);
        strobe.push(beat_strobe);
        if cb.last(config) {
            let (item, data, strobe) = current.take().expect("set above");
            {
                let mut it = item.borrow_mut();
                it.data = data;
                it.strobe = strobe;
            }
            end_write_data(&item);
            if request_ended(&item) {
                ports.request.write(&item);
            }
        }
    }
}

/// A response channel: each beat into the oldest item waiting with its ID;
/// a burst may be interleaved with others of other IDs.
async fn response_thread<C: ResponseSample>(
    cb: &mut C,
    config: &AxiConfig,
    stores: &Stores,
    ports: &Ports,
    run_context: &RunContext,
) {
    let store = stores.responses(C::ACCESS);
    let mut current: Option<u32> = None;
    loop {
        cb.wait_valid().await;
        let id = cb.id(config);
        if current != Some(id) {
            match store.front(id) {
                Some(item) => {
                    current = Some(id);
                    if !item.is_on(AxiEventKind::ResponseBegin) {
                        begin_response(&item);
                    }
                }
                None => {
                    current = None;
                    run_context.warning(format!("unexpected response: id {id:#x}"));
                    continue;
                }
            }
        }
        cb.wait_ready().await;
        if let Some(item) = store.store(id, cb.response(), cb.data(), cb.last(config)) {
            end_response(&item);
            ports.item.write(&item);
            ports.response.write(&item);
            current = None;
        }
    }
}
