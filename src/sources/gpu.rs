//! Graphics card readings from the Windows kernel, the same source Task Manager uses.
//! It works for every maker and loads no vendor library.
use crate::state::Gpu;
use std::ffi::c_void;
use std::time::Instant;
use windows::Wdk::Graphics::Direct3D::*;
use windows::Win32::Foundation::LUID;

pub struct Card {
    handle: u32,
    luid: LUID,
    name: String,
    nodes: u32,
    segments: u32,
    total: u64,
    running: Vec<i64>,
    at: Instant,
}

fn statistics(luid: LUID, kind: D3DKMT_QUERYSTATISTICS_TYPE, index: u32) -> Option<D3DKMT_QUERYSTATISTICS_RESULT> {
    let mut q = D3DKMT_QUERYSTATISTICS { Type: kind, AdapterLuid: luid, ..Default::default() };
    if kind == D3DKMT_QUERYSTATISTICS_SEGMENT {
        q.Anonymous.QuerySegment.SegmentId = index;
    } else if kind == D3DKMT_QUERYSTATISTICS_NODE {
        q.Anonymous.QueryNode.NodeId = index;
    }
    // The binding says `const`, but the kernel writes the answer into the same block.
    let ok = unsafe { D3DKMTQueryStatistics(std::hint::black_box(&mut q) as *mut _ as *const _) }.is_ok();
    ok.then_some(q.QueryResult)
}

fn adapter_info<T>(handle: u32, kind: KMTQUERYADAPTERINFOTYPE, data: &mut T) -> bool {
    let mut q = D3DKMT_QUERYADAPTERINFO {
        hAdapter: handle,
        Type: kind,
        pPrivateDriverData: data as *mut T as *mut c_void,
        PrivateDriverDataSize: size_of::<T>() as u32,
    };
    unsafe { D3DKMTQueryAdapterInfo(&mut q) }.is_ok()
}

/// Bytes in use and in total, in the card's own memory.
fn memory(luid: LUID, segments: u32) -> (u64, u64) {
    (0..segments).filter_map(|i| statistics(luid, D3DKMT_QUERYSTATISTICS_SEGMENT, i)).fold((0, 0), |(used, total), r| {
        let s = unsafe { r.SegmentInformation };
        if s.Aperture != 0 {
            return (used, total); // main memory lent to the card
        }
        (used + s.BytesResident, total + s.CommitLimit)
    })
}

impl Card {
    /// The card with the most memory of its own.
    pub fn find() -> Option<Card> {
        let mut list = [D3DKMT_ADAPTERINFO::default(); 16];
        let mut all = D3DKMT_ENUMADAPTERS2 { NumAdapters: list.len() as u32, pAdapters: list.as_mut_ptr() };
        if unsafe { D3DKMTEnumAdapters2(&mut all) }.is_err() {
            return None;
        }
        let mut best: Option<Card> = None;
        for a in &list[..(all.NumAdapters as usize).min(list.len())] {
            let found = statistics(a.AdapterLuid, D3DKMT_QUERYSTATISTICS_ADAPTER, 0).map(|r| {
                let info = unsafe { r.AdapterInformation };
                (info.NodeCount.min(64), info.NbSegments.min(32))
            });
            let total = found.map_or(0, |(_, segments)| memory(a.AdapterLuid, segments).1);
            // Software and remote displays have no memory of their own.
            if total > 64 << 20 && best.as_ref().is_none_or(|b| total > b.total) {
                let (nodes, segments) = found.unwrap_or_default();
                let mut info: D3DKMT_ADAPTERREGISTRYINFO = unsafe { std::mem::zeroed() };
                let known = adapter_info(a.hAdapter, KMTQAITYPE_ADAPTERREGISTRYINFO, &mut info);
                let raw = if known { crate::apps::wide(&info.AdapterString) } else { "Graphics".into() };
                let card = Card {
                    handle: a.hAdapter,
                    luid: a.AdapterLuid,
                    name: short_name(&raw),
                    nodes,
                    segments,
                    total,
                    running: vec![],
                    at: Instant::now(),
                };
                if let Some(old) = best.replace(card) {
                    close(old.handle);
                }
            } else {
                close(a.hAdapter);
            }
        }
        best
    }

    pub fn read(&mut self) -> Gpu {
        let running: Vec<i64> = (0..self.nodes)
            .map(|i| {
                statistics(self.luid, D3DKMT_QUERYSTATISTICS_NODE, i)
                    .map_or(0, |r| unsafe { r.NodeInformation.GlobalInformation.RunningTime })
            })
            .collect();
        let elapsed = self.at.elapsed().as_nanos() as f64 / 100.0;
        // Each engine of the card counts its own busy time; the busiest one is what a person means by "load".
        let busiest = running.iter().zip(&self.running).map(|(now, before)| now - before).max().unwrap_or(0);
        self.running = running;
        self.at = Instant::now();
        let mut perf = D3DKMT_ADAPTER_PERFDATA::default();
        adapter_info(self.handle, KMTQAITYPE_ADAPTERPERFDATA, &mut perf);
        Gpu {
            name: self.name.clone(),
            load: (100.0 * busiest as f64 / elapsed.max(1.0)).round().clamp(0.0, 100.0) as u32,
            temperature: perf.Temperature / 10,
            used: memory(self.luid, self.segments).0,
            total: self.total,
        }
    }
}

fn close(handle: u32) {
    unsafe {
        let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: handle });
    }
}

fn short_name(name: &str) -> String {
    let mut s = name.replace("(R)", "").replace("(TM)", "").replace(" Graphics", "");
    for maker in ["NVIDIA GeForce ", "NVIDIA ", "AMD ", "Intel "] {
        s = s.replacen(maker, "", 1);
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_short() {
        assert_eq!(short_name("NVIDIA GeForce RTX 3060"), "RTX 3060");
        assert_eq!(short_name("AMD Radeon(TM) RX 7800 XT"), "Radeon RX 7800 XT");
        assert_eq!(short_name("Intel(R) Arc(TM) A770 Graphics"), "Arc A770");
    }

    /// Prints this machine's card: `cargo test card -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a graphics card"]
    fn card_answers() {
        let mut card = Card::find().expect("a card");
        card.read();
        std::thread::sleep(std::time::Duration::from_secs(1));
        println!("{:?}", card.read());
    }
}
