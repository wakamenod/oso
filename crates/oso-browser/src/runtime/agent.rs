//! The agents' pages (ADR 0206, "The agent", B6a): opened with the agent's client in a request
//! context of their agent's own, in memory, by the owner number oso gives each agent, which oso
//! makes when that agent first wants a page and which lasts until oso forgets it; and the sites
//! they may load.
//!
//! Must not depend on: `crate`, the root, which only wires.
//!
//! - The context has no cache path, so CEF keeps it in memory: no cookie, cache or storage of
//!   the person's profile, and none of its own on disk. CEF makes it ready after a while; no
//!   agent's page is made before.

use std::ffi::c_void;
use std::ptr::NonNull;
use std::time::Instant;

use super::Cef;
use crate::capi::cef_request_context_settings_t;
use crate::handlers::agent::AgentContext;
use crate::handlers::{PageId, give_back};

impl Cef {
    /// Whether the pages of the agent `owner` may be made: its request context is ready. The
    /// first call for an owner makes its context, and [`crate::Event::AgentReady`] says when
    /// it is ready. Two owners share nothing: no cookie, cache or storage.
    pub fn agent_ready(&self, owner: u64) -> bool {
        if let Some((_, held)) =
            (self.hooks.pages().agent_contexts.iter()).find(|(held, _)| *held == owner)
        {
            return held.ready;
        }
        // SAFETY: all zeros is valid: no cache path, so in memory, and CEF's defaults.
        let mut settings: cef_request_context_settings_t = unsafe { std::mem::zeroed() };
        settings.size = size_of::<cef_request_context_settings_t>();
        settings.persist_session_cookies = 0;
        // SAFETY: on the main thread, after CEF started; the settings live over the call, and
        // the handler lives for good. CEF gives the context with a reference oso keeps.
        let context = unsafe {
            (self.hooks.table.request_context_create_context)(&settings, self.agent.context)
        };
        if let Some(context) = NonNull::new(context) {
            let held = AgentContext {
                context,
                ready: false,
            };
            self.hooks.pages().agent_contexts.push((owner, held));
        }
        false
    }

    /// Opens `address` in a new agent's page, a view CEF puts in `parent` (an `NSView *` of
    /// oso's window, which must outlive the page's close) at its top left, `width` x `height`
    /// points, in the request context of the agent `owner`. The caller checked `address`
    /// against the agent's list, which CEF checks again at every load (B6a). `None` if the
    /// context is not ready ([`Cef::agent_ready`]) or CEF made no page.
    pub fn open_agent(
        &self,
        owner: u64,
        parent: NonNull<c_void>,
        width: u32,
        height: u32,
        address: &str,
    ) -> Option<PageId> {
        let context = {
            let pages = self.hooks.pages();
            let (_, held) = (pages.agent_contexts.iter())
                .find(|(held, context)| *held == owner && context.ready)?;
            held.context
        };
        self.make_page(
            parent,
            (width, height),
            address,
            self.agent.client,
            Some(context),
            true,
        )
    }

    /// Sets the sites the agent's pages may load (B6a): hosts in ASCII, which this lowercases,
    /// each taking its subdomains. From now on no frame of an agent's page loads another;
    /// [`crate::Event::AgentRefused`] says what was stopped.
    pub fn set_agent_sites(&self, sites: &[String]) {
        self.hooks.pages().agent_sites =
            sites.iter().map(|site| site.to_ascii_lowercase()).collect();
    }

    /// Sets the hosts the person let agents open (`[browser] agent_sites` aside): hosts in
    /// ASCII, which this lowercases, each only itself, not its subdomains. From now on a frame
    /// of an agent's page may load them too, as [`crate::agent_host`] reads an address's host.
    pub fn set_agent_hosts(&self, hosts: &[String]) {
        self.hooks.pages().agent_hosts =
            hosts.iter().map(|host| host.to_ascii_lowercase()).collect();
    }

    /// Lets go of the request context of the agent `owner`, once its pages have closed, so that
    /// its next page starts in a new one, with none of the cookies or storage of the pages
    /// before. A page still open keeps the context it was made in.
    pub fn forget_agent_context(&self, owner: u64) {
        let held = {
            let mut pages = self.hooks.pages();
            let at = (pages.agent_contexts.iter()).position(|(held, _)| *held == owner);
            at.map(|at| pages.agent_contexts.remove(at).1)
        };
        if let Some(held) = held {
            // SAFETY: the reference `cef_request_context_create_context` gave, used no more.
            unsafe { give_back(held.context.as_ptr()) };
        }
    }

    /// Guards `page`, a person's page lent to an agent, until `until`, as the agent just acted
    /// on it (B6c): until then, a new window, a download, a JavaScript dialog or a file chooser
    /// of the page is refused, a dialog dismissed as an agent's page's are, and
    /// [`crate::Refusal::Guarded`] says so. A later call for the page replaces its guard.
    pub fn guard_page(&self, page: PageId, until: Instant) {
        let now = Instant::now();
        let mut pages = self.hooks.pages();
        (pages.guarded).retain(|(held, ends)| *held != page && *ends > now);
        pages.guarded.push((page, until));
    }

    /// The owners whose request contexts oso holds.
    pub fn agent_owners(&self) -> Vec<u64> {
        (self.hooks.pages().agent_contexts.iter())
            .map(|(owner, _)| *owner)
            .collect()
    }
}
