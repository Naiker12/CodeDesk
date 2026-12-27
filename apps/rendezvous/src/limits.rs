// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

struct Client {
    tokens: f64,
    updated: Instant,
    active: usize,
}
pub struct Limits {
    global: Arc<Semaphore>,
    clients: Mutex<HashMap<IpAddr, Client>>,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            global: Arc::new(Semaphore::new(128)),
            clients: Mutex::new(HashMap::new()),
        }
    }
}
pub struct Permit {
    limits: Arc<Limits>,
    ip: IpAddr,
    _global: OwnedSemaphorePermit,
}
impl Drop for Permit {
    fn drop(&mut self) {
        if let Some(client) = self
            .limits
            .clients
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get_mut(&self.ip)
        {
            client.active = client.active.saturating_sub(1);
        }
    }
}
impl Limits {
    pub fn admit(self: &Arc<Self>, ip: IpAddr) -> Result<Permit, ()> {
        let global = self.global.clone().try_acquire_owned().map_err(|_| ())?;
        let now = Instant::now();
        let mut clients = self.clients.lock().unwrap_or_else(|p| p.into_inner());
        if !clients.contains_key(&ip) {
            if clients.len() >= 8192 {
                clients.retain(|_, c| {
                    c.active > 0 || now.duration_since(c.updated) < Duration::from_secs(300)
                });
                if clients.len() >= 8192 {
                    return Err(());
                }
            }
            clients.insert(
                ip,
                Client {
                    tokens: 120.,
                    updated: now,
                    active: 0,
                },
            );
        }
        let client = clients.get_mut(&ip).expect("client exists");
        client.tokens =
            (client.tokens + now.duration_since(client.updated).as_secs_f64()).min(120.);
        client.updated = now;
        if client.active >= 8 || client.tokens < 1.0 {
            return Err(());
        }
        client.tokens -= 1.0;
        client.active += 1;
        Ok(Permit {
            limits: self.clone(),
            ip,
            _global: global,
        })
    }
    /// 120 request/ID units of burst, replenishing one unit per second.
    /// Uses TCP peer IP only: forged forwarding headers never grant a fresh budget.
    pub fn charge(&self, ip: IpAddr, cost: u32) -> bool {
        let now = Instant::now();
        let mut clients = self.clients.lock().unwrap_or_else(|p| p.into_inner());
        if !clients.contains_key(&ip) {
            if clients.len() >= 8192 {
                clients.retain(|_, c| {
                    c.active > 0 || now.duration_since(c.updated) < Duration::from_secs(300)
                });
                if clients.len() >= 8192 {
                    return false;
                }
            }
            clients.insert(
                ip,
                Client {
                    tokens: 120.,
                    updated: now,
                    active: 0,
                },
            );
        }
        let c = clients.get_mut(&ip).expect("client exists");
        c.tokens = (c.tokens + now.duration_since(c.updated).as_secs_f64()).min(120.);
        c.updated = now;
        if c.tokens < cost as f64 {
            return false;
        }
        c.tokens -= cost as f64;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounds_concurrency_and_presence_scan_budget() {
        let limits = Arc::new(Limits::default());
        let ip = "127.0.0.1".parse().unwrap();
        let permits: Vec<_> = (0..8).map(|_| limits.admit(ip).unwrap()).collect();
        let tokens_before_reject = limits.clients.lock().unwrap().get(&ip).unwrap().tokens;
        assert!(limits.admit(ip).is_err());
        let tokens_after_reject = limits.clients.lock().unwrap().get(&ip).unwrap().tokens;
        assert!(
            tokens_after_reject >= tokens_before_reject,
            "concurrency-rejected connection must not consume rate-limit tokens"
        );
        drop(permits);
        assert!(limits.admit(ip).is_ok());
        assert!(limits.charge(ip, 50));
        assert!(limits.charge(ip, 50));
        assert!(!limits.charge(ip, 50));
        let mut permits = Vec::new();
        for n in 1..=128 {
            permits.push(
                limits
                    .admit(std::net::Ipv4Addr::new(10, 0, 0, n).into())
                    .unwrap(),
            );
        }
        assert!(limits.admit("192.0.2.1".parse().unwrap()).is_err());
    }
}
