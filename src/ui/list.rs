//! The server list in the design package: a search box, three orders, and the
//! rows grouped under the subscription they came from.
//!
//! The decisions are `v2rayrust::design::servers`, which is pure and tested off
//! Windows. This file turns the app's own state into those rows and back into
//! indices, so the list keeps drawing rows with the same `server_card` the
//! classic window uses: the design changes the order and the headings, not the
//! row itself.

use crate::*;
use v2rayrust::design::servers::{self, Row};

impl App {
    /// The list as the design layer sees it: one row per stored server, with
    /// the latency the app already measured and nothing invented for a server
    /// that was never tested.
    pub(crate) fn server_rows(&self) -> Vec<(usize, Row)> {
        self.st
            .servers
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let lat = self.lat.get(&s.key());
                let (latency_ms, failed) = match lat {
                    Some(Ok(d)) => (Some(d.ms as u32), false),
                    Some(Err(_)) => (None, true),
                    None => (None, false),
                };
                let group = s
                    .sub_id
                    .as_deref()
                    .and_then(|id| self.st.subs.iter().find(|x| x.id == id))
                    .map(|x| x.name.clone());
                (
                    i,
                    Row {
                        name: if s.name.trim().is_empty() {
                            format!("{}:{}", s.shown_address(), s.port)
                        } else {
                            s.name.clone()
                        },
                        host: s.shown_host(),
                        protocol: s.protocol_line(),
                        group,
                        latency_ms,
                        failed,
                        using: i == self.st.selected,
                        last_used: 0,
                    },
                )
            })
            .collect()
    }

    /// The order the list is drawn in, with the heading to put before each run
    /// of rows. Empty when the search matches nothing, which the page says in
    /// words rather than leaving a blank list.
    ///
    /// Positions, not rows: the page draws from the stored list, so the only
    /// thing it needs from the order is which stored row goes where. The rows
    /// are built once, and the order built from them is kept until one of its
    /// inputs changes - the page, the picked rows and the drag all ask for it
    /// inside one frame, and each of them used to rebuild every row and then
    /// find each row by value, which is the square of the list per frame.
    pub(crate) fn list_order(&self) -> std::sync::Arc<Vec<(Option<String>, Vec<usize>)>> {
        let key = self.list_fingerprint();
        if let Some((k, v)) = self.order_cache.borrow().as_ref() {
            if *k == key {
                return v.clone();
            }
        }
        let rows: Vec<(usize, Row)> = self.server_rows();
        let flat: Vec<Row> = rows.into_iter().map(|(_, r)| r).collect();
        let mut kept = servers::filter_index(&flat, &self.search);
        servers::sort_index(&flat, self.sort_by, &mut kept);
        // the drawn rows changed, so what each of them cost to draw is no longer
        // the same list of rows
        self.row_h.borrow_mut().clear();
        let out: std::sync::Arc<Vec<(Option<String>, Vec<usize>)>> = std::sync::Arc::new(
            servers::group_index(&flat, &kept)
                .into_iter()
                .map(|(head, idxs)| (Some(head), idxs))
                .collect(),
        );
        *self.order_cache.borrow_mut() = Some((key, out.clone()));
        out
    }

    /// A fingerprint of everything the drawn order depends on: the order, the
    /// search, which row is in use, every stored server's own fields, the
    /// subscription names that become headings, and every measured latency. It
    /// is cheaper than rebuilding the rows, and it cannot go stale the way a
    /// dirty flag can - a flag that misses one of the places the list changes
    /// shows him an order that is simply wrong.
    fn list_fingerprint(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        servers::sort_key(self.sort_by).hash(&mut h);
        self.search.hash(&mut h);
        self.st.selected.hash(&mut h);
        self.st.servers.len().hash(&mut h);
        for s in &self.st.servers {
            s.name.hash(&mut h);
            // the two the row actually shows, so a locked server's hidden
            // address cannot reach this even as a hash, and a change to a
            // hidden address does not rebuild a list that looks the same
            s.shown_address().hash(&mut h);
            s.shown_host().hash(&mut h);
            s.locked.hash(&mut h);
            s.port.hash(&mut h);
            s.protocol.hash(&mut h);
            s.network.hash(&mut h);
            s.security.hash(&mut h);
            s.sub_id.hash(&mut h);
        }
        for sub in &self.st.subs {
            sub.id.hash(&mut h);
            sub.name.hash(&mut h);
        }
        // the readings, order-independent: the map's own iteration order is not
        // part of what the list shows
        let mut lat: u64 = 0;
        for (k, v) in &self.lat {
            let mut e = std::collections::hash_map::DefaultHasher::new();
            k.hash(&mut e);
            match v {
                Ok(d) => {
                    0u8.hash(&mut e);
                    d.ms.hash(&mut e);
                }
                Err(x) => {
                    1u8.hash(&mut e);
                    x.hash(&mut e);
                }
            }
            lat = lat.wrapping_add(e.finish());
        }
        lat.hash(&mut h);
        h.finish()
    }

}
