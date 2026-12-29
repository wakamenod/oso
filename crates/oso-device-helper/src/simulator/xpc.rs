//! The calls of the system's `libxpc` that reach a service inside a simulator (ADR 0357, steps 3 and 5).
//!
//! Must not depend on: which service that is, what is said to it, or when.
//!
//! - All are found by name in the system's own library, so one that a new macOS has no more is no
//!   [`Xpc`], and nothing else ends by it. Two are in no header of Apple's: [`Private`].
//! - An XPC object is an Objective-C object, so `Retained` counts it.
//! - A connection's news and its answers come on the queue it is opened with. They may come after
//!   it is dropped, so what they do holds nothing of it.

use std::ffi::{CStr, c_char, c_void};
use std::path::Path;
use std::ptr;
use std::sync::Arc;

use block2::{Block, RcBlock};
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use oso_platform::library::Library;

/// The system's library, which has `libxpc` in it. Only the system can write there.
const SYSTEM: &str = "/usr/lib/libSystem.B.dylib";

pub(super) type Object = Retained<AnyObject>;

type Handler = Block<dyn Fn(*mut AnyObject)>;
type Create =
    unsafe extern "C" fn(*const *const c_char, *const *mut AnyObject, usize) -> *mut AnyObject;
type SetText = unsafe extern "C" fn(*const AnyObject, *const c_char, *const c_char);
type SetCount = unsafe extern "C" fn(*const AnyObject, *const c_char, u64);
type SetPart = unsafe extern "C" fn(*const AnyObject, *const c_char, f64);
type SetIs = unsafe extern "C" fn(*const AnyObject, *const c_char, bool);
type SetData = unsafe extern "C" fn(*const AnyObject, *const c_char, *const c_void, usize);
type SetValue = unsafe extern "C" fn(*const AnyObject, *const c_char, *const AnyObject);
type GetText = unsafe extern "C" fn(*const AnyObject, *const c_char) -> *const c_char;
type GetData = unsafe extern "C" fn(*const AnyObject, *const c_char, *mut usize) -> *const c_void;
type GetValue = unsafe extern "C" fn(*const AnyObject, *const c_char) -> *mut AnyObject;
type Kind = unsafe extern "C" fn(*const AnyObject) -> *const c_void;
type Hears = unsafe extern "C" fn(*const AnyObject, *const Handler);
type OnQueue = unsafe extern "C" fn(*const AnyObject, *const DispatchQueue);
type Does = unsafe extern "C" fn(*const AnyObject);
type Send = unsafe extern "C" fn(*const AnyObject, *const AnyObject);
type Ask =
    unsafe extern "C" fn(*const AnyObject, *const AnyObject, *const DispatchQueue, *const Handler);
type Connect = unsafe extern "C" fn(*const AnyObject) -> *mut AnyObject;
type OfPort = unsafe extern "C" fn(u32, u64, u64) -> *mut AnyObject;

/// The calls, each as its header says it is called.
pub(super) struct Xpc {
    create: Create,
    set_text: SetText,
    set_count: SetCount,
    set_part: SetPart,
    set_is: SetIs,
    set_data: SetData,
    set_value: SetValue,
    get_text: GetText,
    get_data: GetData,
    get_value: GetValue,
    kind: Kind,
    /// What `kind` gives for a dictionary. An error is of another.
    dictionary: *const c_void,
    hears: Hears,
    on_queue: OnQueue,
    resume: Does,
    cancel: Does,
    send: Send,
    ask: Ask,
    /// None if this macOS has them no more.
    private: Option<Private>,
}

/// What reaches into a simulator. How the two that no header has are called is known from what others
/// found.
struct Private {
    /// An endpoint of a port in a simulator, which takes the port over.
    of_port: OfPort,
    /// This one is in the headers.
    connect: Connect,
    /// Lets the service in the simulator get what this Mac sends.
    enable: Does,
}

// SAFETY: they are the addresses of functions and of a constant in a library that stays loaded, and
// XPC's functions may be called on any thread.
unsafe impl std::marker::Send for Xpc {}
// SAFETY: as above; nothing in it changes.
unsafe impl Sync for Xpc {}

/// The function `name` of the library.
///
/// # Safety
///
/// `F` is the type of a pointer to that function.
unsafe fn function<F: Copy>(library: &Library, name: &CStr) -> Option<F> {
    const { assert!(size_of::<F>() == size_of::<*mut c_void>()) };
    let at = library.symbol(name)?;
    // SAFETY: `F` is a pointer to a function, as the caller says, and of this size, as just seen.
    Some(unsafe { std::mem::transmute_copy(&at) })
}

impl Xpc {
    pub(super) fn load() -> Option<Self> {
        let library = Library::open(Path::new(SYSTEM)).ok()?;
        let of = &library;
        // SAFETY: each type is what the headers `xpc/xpc.h` and `xpc/connection.h` declare for the
        // function of that name, and for the private two what `Private` says.
        unsafe {
            let private = || {
                Some(Private {
                    of_port: function(of, c"xpc_endpoint_create_mach_port_4sim")?,
                    connect: function(of, c"xpc_connection_create_from_endpoint")?,
                    enable: function(of, c"xpc_connection_enable_sim2host_4sim")?,
                })
            };
            Some(Self {
                create: function(of, c"xpc_dictionary_create")?,
                set_text: function(of, c"xpc_dictionary_set_string")?,
                set_count: function(of, c"xpc_dictionary_set_uint64")?,
                set_part: function(of, c"xpc_dictionary_set_double")?,
                set_is: function(of, c"xpc_dictionary_set_bool")?,
                set_data: function(of, c"xpc_dictionary_set_data")?,
                set_value: function(of, c"xpc_dictionary_set_value")?,
                get_text: function(of, c"xpc_dictionary_get_string")?,
                get_data: function(of, c"xpc_dictionary_get_data")?,
                get_value: function(of, c"xpc_dictionary_get_value")?,
                kind: function(of, c"xpc_get_type")?,
                dictionary: of.symbol(c"_xpc_type_dictionary")?.as_ptr(),
                hears: function(of, c"xpc_connection_set_event_handler")?,
                on_queue: function(of, c"xpc_connection_set_target_queue")?,
                resume: function(of, c"xpc_connection_resume")?,
                cancel: function(of, c"xpc_connection_cancel")?,
                send: function(of, c"xpc_connection_send_message")?,
                ask: function(of, c"xpc_connection_send_message_with_reply")?,
                private: private(),
            })
        }
    }

    /// A connection to the service in a simulator whose port this is, not opened yet. It takes the
    /// port over.
    ///
    /// # Safety
    ///
    /// The port is a right to send that is the caller's, as CoreSimulator's look for a service gives.
    pub(super) unsafe fn of_port(&self, port: u32) -> Option<Object> {
        let private = self.private.as_ref()?;
        // SAFETY: the caller has the port, and the two zeros are what others give too. Both calls
        // give null or a new object, which is this one's to count.
        unsafe {
            let endpoint = Retained::from_raw((private.of_port)(port, 0, 0))?;
            let connection = Retained::from_raw((private.connect)(&raw const *endpoint))?;
            (private.enable)(&raw const *connection);
            Some(connection)
        }
    }

    /// A message with nothing in it.
    pub(super) fn message(&self) -> Option<Message<'_>> {
        // SAFETY: with a count of 0 no key and no value is read. It gives a new object.
        let object = unsafe { Retained::from_raw((self.create)(ptr::null(), ptr::null(), 0)) };
        object.map(|object| Message { xpc: self, object })
    }

    fn is_dictionary(&self, object: *const AnyObject) -> bool {
        // SAFETY: XPC gave the object, and it lives during the call.
        !object.is_null() && unsafe { (self.kind)(object) } == self.dictionary
    }
}

/// A dictionary to send. A key is written once.
pub(super) struct Message<'a> {
    xpc: &'a Xpc,
    object: Object,
}

impl<'x> Message<'x> {
    /// Another one, with nothing in it.
    #[cfg(test)]
    pub(super) fn another(&self) -> Message<'x> {
        self.xpc.message().unwrap()
    }

    pub(super) fn text(self, key: &CStr, text: &CStr) -> Self {
        // SAFETY: the object is a dictionary, and both strings are copied.
        unsafe { (self.xpc.set_text)(&raw const *self.object, key.as_ptr(), text.as_ptr()) };
        self
    }

    pub(super) fn count(self, key: &CStr, count: u64) -> Self {
        // SAFETY: the object is a dictionary, and the key is copied.
        unsafe { (self.xpc.set_count)(&raw const *self.object, key.as_ptr(), count) };
        self
    }

    pub(super) fn part(self, key: &CStr, part: f64) -> Self {
        // SAFETY: as in `count`.
        unsafe { (self.xpc.set_part)(&raw const *self.object, key.as_ptr(), part) };
        self
    }

    pub(super) fn is(self, key: &CStr, is: bool) -> Self {
        // SAFETY: as in `count`.
        unsafe { (self.xpc.set_is)(&raw const *self.object, key.as_ptr(), is) };
        self
    }

    pub(super) fn data(self, key: &CStr, data: &[u8]) -> Self {
        let (at, from) = (&raw const *self.object, data.as_ptr().cast());
        // SAFETY: as in `count`; so many bytes are there, and are copied.
        unsafe { (self.xpc.set_data)(at, key.as_ptr(), from, data.len()) };
        self
    }

    pub(super) fn with(self, key: &CStr, message: &Message<'_>) -> Self {
        let (into, value) = (&raw const *self.object, &raw const *message.object);
        // SAFETY: both are dictionaries, and the one that takes the other counts it.
        unsafe { (self.xpc.set_value)(into, key.as_ptr(), value) };
        self
    }
}

/// A dictionary that came as an answer, for as long as its handler runs.
pub(super) struct Answer<'a> {
    xpc: &'a Xpc,
    object: &'a AnyObject,
}

impl<'a> Answer<'a> {
    /// `object`, if it is a dictionary.
    ///
    /// # Safety
    ///
    /// It is null or an XPC object that lives as long as `'a`.
    unsafe fn new(xpc: &'a Xpc, object: *const AnyObject) -> Option<Self> {
        // SAFETY: as the caller says; a null pointer is no dictionary.
        let object = unsafe { object.as_ref() }.filter(|_| xpc.is_dictionary(object))?;
        Some(Self { xpc, object })
    }

    pub(super) fn text(&self, key: &CStr) -> Option<&CStr> {
        // SAFETY: the object is a dictionary. What this gives is null, if there is no such string, or
        // lives as long as the dictionary, and ends in a zero byte.
        unsafe {
            let text = (self.xpc.get_text)(self.object, key.as_ptr());
            (!text.is_null()).then(|| CStr::from_ptr(text))
        }
    }

    /// The dictionary in it.
    pub(super) fn part(&self, key: &CStr) -> Option<Answer<'_>> {
        // SAFETY: as in `text`; what is in a dictionary is not counted anew.
        unsafe { Answer::new(self.xpc, (self.xpc.get_value)(self.object, key.as_ptr())) }
    }

    /// The bytes in it, which are not copied.
    pub(super) fn data(&self, key: &CStr) -> Option<&[u8]> {
        let mut len = 0;
        // SAFETY: as in `text`; it writes how many bytes there are.
        let from = unsafe { (self.xpc.get_data)(self.object, key.as_ptr(), &raw mut len) };
        // SAFETY: so many bytes are there, and live as long as the dictionary, in which nothing
        // changes.
        (!from.is_null()).then(|| unsafe { std::slice::from_raw_parts(from.cast(), len) })
    }
}

/// An open connection. It ends when this is dropped.
pub(super) struct Connection {
    xpc: Arc<Xpc>,
    object: Object,
}

// SAFETY: XPC's connections may be used from any thread, and are counted as any object is.
unsafe impl std::marker::Send for Connection {}
// SAFETY: as above, also from two at once.
unsafe impl Sync for Connection {}

impl Connection {
    /// Opens `object`, a connection just made. `lost` is told each time that the other end went.
    pub(super) fn open(
        xpc: Arc<Xpc>,
        object: Object,
        queue: &DispatchQueue,
        lost: impl Fn() + std::marker::Send + 'static,
    ) -> Self {
        let its = Arc::clone(&xpc);
        let hears: RcBlock<dyn Fn(*mut AnyObject)> = RcBlock::new(move |event: *mut AnyObject| {
            // The service says nothing by itself: what is no message is an error.
            if !its.is_dictionary(event) {
                lost();
            }
        });
        let at = &raw const *object;
        // SAFETY: a connection that is not open yet takes a queue and a handler, both of which it
        // keeps a count of, and is then opened, once. The handler holds only what may cross threads.
        unsafe {
            (xpc.on_queue)(at, queue);
            (xpc.hears)(at, &raw const *hears);
            (xpc.resume)(at);
        }
        Self { xpc, object }
    }

    /// Sends `message`, and waits for nothing.
    pub(super) fn send(&self, message: &Message<'_>) {
        // SAFETY: the connection is open, and it counts the message for as long as it needs it.
        unsafe { (self.xpc.send)(&raw const *self.object, &raw const *message.object) };
    }

    /// Sends `message`, and tells `answered` on `queue` what the other end answered, or that it
    /// went.
    pub(super) fn ask(
        &self,
        message: &Message<'_>,
        queue: &DispatchQueue,
        answered: impl Fn(Option<Answer<'_>>) + std::marker::Send + 'static,
    ) {
        let its = Arc::clone(&self.xpc);
        let answered: RcBlock<dyn Fn(*mut AnyObject)> =
            RcBlock::new(move |answer: *mut AnyObject| {
                // SAFETY: XPC gives an object that lives until this handler ends.
                answered(unsafe { Answer::new(&its, answer) });
            });
        let (at, message) = (&raw const *self.object, &raw const *message.object);
        // SAFETY: as in `send`; the queue and the handler are counted too, and the handler holds
        // only what may cross threads.
        unsafe { (self.xpc.ask)(at, message, queue, &raw const *answered) };
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // SAFETY: the connection was opened, and may be ended at any time, by any thread.
        unsafe { (self.xpc.cancel)(&raw const *self.object) };
    }
}

/// The other end, in the test's own process: what a simulator's input service is to the helper.
#[cfg(test)]
pub(super) mod peer {
    use std::sync::Mutex;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::Duration;

    use dispatch2::DispatchRetained;

    use super::{
        Answer, AnyObject, Arc, CStr, Connect, DispatchQueue, Does, Hears, Library, Message,
        Object, OnQueue, Path, RcBlock, Retained, SYSTEM, Send, Xpc, c_char, function, ptr,
    };

    type Create = unsafe extern "C" fn(*const c_char, *const DispatchQueue) -> *mut AnyObject;
    type Gives = unsafe extern "C" fn(*const AnyObject) -> *mut AnyObject;
    type Count = unsafe extern "C" fn(*const AnyObject, *const c_char) -> u64;
    type Part = unsafe extern "C" fn(*const AnyObject, *const c_char) -> f64;
    type Is = unsafe extern "C" fn(*const AnyObject, *const c_char) -> bool;
    type Text = unsafe extern "C" fn(*const AnyObject, *const c_char) -> *const c_char;
    type Value = unsafe extern "C" fn(*const AnyObject, *const c_char) -> *mut AnyObject;

    /// What a message said: its kind and its service, whether it asks for an answer, and what is in
    /// it, written as `down 0.25 0.5`.
    pub(in super::super) type Said = (String, String, bool, String);

    /// Makes an answer of a message and of one with nothing in it, if it answers.
    pub(in super::super) type Answering =
        dyn for<'a> Fn(&Answer<'_>, Message<'a>) -> Option<Message<'a>> + std::marker::Send + Sync;
    /// Gives what to answer, if anything.
    type Answers = dyn Fn(&Calls, &Xpc, *const AnyObject, &Sender<Said>) -> Option<Object>
        + std::marker::Send
        + Sync;

    struct Calls {
        reply: Gives,
        send: Send,
        count: Count,
        part: Part,
        is: Is,
        text: Text,
        value: Value,
        hears: Hears,
        on_queue: OnQueue,
        resume: Does,
        cancel: Does,
        connect: Connect,
        endpoint: Gives,
    }

    pub(in super::super) struct Peer {
        calls: Arc<Calls>,
        listener: Object,
        queue: DispatchRetained<DispatchQueue>,
        ends: Arc<Mutex<Vec<usize>>>,
        said: Receiver<Said>,
    }

    impl Calls {
        fn read(&self, message: *const AnyObject) -> Said {
            let words = |key: &CStr| {
                // SAFETY: the message is a dictionary; the text lives as long as it does.
                let text = unsafe { (self.text)(message, key.as_ptr()) };
                assert!(!text.is_null(), "{key:?}");
                // SAFETY: as above, and it ends in a zero byte.
                unsafe { CStr::from_ptr(text) }.to_str().unwrap().to_owned()
            };
            // SAFETY: as above. What a dictionary has is not counted anew.
            let (payload, asks) = unsafe {
                let payload = (self.value)(message, c"payload".as_ptr());
                (payload, (self.is)(message, c"isBarrier".as_ptr()))
            };
            assert!(!payload.is_null());
            let kind = words(c"messageType");
            // SAFETY: as above; a key that is not there is 0.
            let count = |key: &CStr| unsafe { (self.count)(payload, key.as_ptr()) };
            let said = if kind == "IndigoDigitizerEvent" {
                // SAFETY: as above.
                let (x, y) = unsafe {
                    let point = (self.value)(payload, c"pointOne".as_ptr());
                    (
                        (self.part)(point, c"x".as_ptr()),
                        (self.part)(point, c"y".as_ptr()),
                    )
                };
                let (does, edge, on) = (count(c"eventType"), count(c"edge"), count(c"target"));
                format!("{does} {x:.3} {y:.3} {edge} {on}")
            } else {
                let (page, code) = (count(c"usagePage"), count(c"usageCode"));
                format!("{page:#x} {code:#x} {}", count(c"state"))
            };
            (kind, words(c"featureIdentifier"), asks, said)
        }
    }

    impl Peer {
        /// One that takes this long for each message, and answers what asks for an answer; or one
        /// that never does.
        pub(in super::super) fn new(answers: Option<Duration>) -> Self {
            Self::made(Box::new(move |calls, _, message, says| {
                std::thread::sleep(answers.unwrap_or_default());
                let said = calls.read(message);
                let asks = said.2;
                let _ = says.send(said);
                // SAFETY: the message asks for an answer, which is a new object.
                (asks && answers.is_some())
                    .then(|| unsafe { Retained::from_raw((calls.reply)(message)).unwrap() })
            }))
        }

        /// One that says what `answers` makes of a message and an answer with nothing in it, if that
        /// is anything.
        pub(in super::super) fn answering(answers: Box<Answering>) -> Self {
            Self::made(Box::new(move |calls, xpc, message, _| {
                // SAFETY: the message lives until the handler that got it ends, and asks for an
                // answer, which is a new object.
                let (asked, object) = unsafe {
                    let object = Retained::from_raw((calls.reply)(message)).unwrap();
                    (Answer::new(xpc, message).unwrap(), object)
                };
                // Letting it go unsent would say that there is no answer: it is kept for good.
                std::mem::forget(object.clone());
                answers(&asked, Message { xpc, object }).map(|answer| answer.object)
            }))
        }

        fn made(answers: Box<Answers>) -> Self {
            let answers = Arc::new(answers);
            let library = Library::open(Path::new(SYSTEM)).unwrap();
            let of = &library;
            // SAFETY: each type is what the headers of XPC declare for the function of that name.
            let calls = unsafe {
                Arc::new(Calls {
                    reply: function(of, c"xpc_dictionary_create_reply").unwrap(),
                    send: function(of, c"xpc_connection_send_message").unwrap(),
                    count: function(of, c"xpc_dictionary_get_uint64").unwrap(),
                    part: function(of, c"xpc_dictionary_get_double").unwrap(),
                    is: function(of, c"xpc_dictionary_get_bool").unwrap(),
                    text: function(of, c"xpc_dictionary_get_string").unwrap(),
                    value: function(of, c"xpc_dictionary_get_value").unwrap(),
                    hears: function(of, c"xpc_connection_set_event_handler").unwrap(),
                    on_queue: function(of, c"xpc_connection_set_target_queue").unwrap(),
                    resume: function(of, c"xpc_connection_resume").unwrap(),
                    cancel: function(of, c"xpc_connection_cancel").unwrap(),
                    connect: function(of, c"xpc_connection_create_from_endpoint").unwrap(),
                    endpoint: function(of, c"xpc_endpoint_create").unwrap(),
                })
            };
            // SAFETY: as above. With no name it is a listener of this process alone.
            let listener = unsafe {
                let create: Create = function(of, c"xpc_connection_create").unwrap();
                Retained::from_raw(create(ptr::null(), ptr::null())).unwrap()
            };
            let queue = DispatchQueue::new("dev.oso.peer", None);
            let (says, said): (Sender<Said>, _) = channel();
            let ends = Arc::new(Mutex::new(Vec::new()));
            let (its, xpc, all) = (Arc::clone(&calls), Xpc::load().unwrap(), Arc::clone(&ends));
            let (xpc, on) = (Arc::new(xpc), queue.clone());
            let comes: RcBlock<dyn Fn(*mut AnyObject)> =
                RcBlock::new(move |end: *mut AnyObject| {
                    // SAFETY: every XPC object has a type.
                    let kind = unsafe { (xpc.kind)(end) };
                    let library = Library::open(Path::new(SYSTEM)).unwrap();
                    let connection = library.symbol(c"_xpc_type_connection").unwrap();
                    if !std::ptr::eq(kind, connection.as_ptr()) {
                        return;
                    }
                    let (calls, xpc, says) = (Arc::clone(&its), Arc::clone(&xpc), says.clone());
                    let at = end as usize;
                    let answers = Arc::clone(&answers);
                    let hears: RcBlock<dyn Fn(*mut AnyObject)> =
                        RcBlock::new(move |message: *mut AnyObject| {
                            if !xpc.is_dictionary(message) {
                                return;
                            }
                            if let Some(reply) = answers(&calls, &xpc, message, &says) {
                                // SAFETY: it goes back on the connection the message came on.
                                unsafe {
                                    (calls.send)(at as *const AnyObject, &raw const *reply);
                                }
                            }
                        });
                    // SAFETY: a new connection, kept until the test's end, is given a handler and
                    // opened once.
                    unsafe {
                        std::mem::forget(Retained::retain(end));
                        (its.on_queue)(end, &raw const *on);
                        (its.hears)(end, &raw const *hears);
                        (its.resume)(end);
                    }
                    all.lock().unwrap().push(at);
                });
            let at = &raw const *listener;
            // SAFETY: as above, for the listener.
            unsafe {
                (calls.on_queue)(at, &raw const *queue);
                (calls.hears)(at, &raw const *comes);
                (calls.resume)(at);
            }
            Self {
                calls,
                listener,
                queue,
                ends,
                said,
            }
        }

        /// A connection to it that is not open yet, as one to a simulator's service is got.
        pub(in super::super) fn connection(&self) -> Option<Object> {
            // SAFETY: both give a new object, of a listener and of its endpoint.
            unsafe {
                let endpoint = (self.calls.endpoint)(&raw const *self.listener);
                let endpoint = Retained::from_raw(endpoint)?;
                Retained::from_raw((self.calls.connect)(&raw const *endpoint))
            }
        }

        /// The next message that came.
        pub(in super::super) fn said(&self) -> Said {
            self.said.recv_timeout(Duration::from_secs(20)).unwrap()
        }

        /// The messages that came by now, without waiting for one.
        pub(in super::super) fn has(&self) -> Vec<Said> {
            self.said.try_iter().collect()
        }

        /// Whether nothing more came by now.
        pub(in super::super) fn is_quiet(&self) -> bool {
            self.queue.exec_sync(|| {});
            self.said.try_recv().is_err()
        }

        /// Ends the connections it has, as a service that dies does.
        pub(in super::super) fn dies(&self) {
            for end in self.ends.lock().unwrap().drain(..) {
                // SAFETY: a connection that was opened, and is still counted.
                unsafe { (self.calls.cancel)(end as *const AnyObject) };
            }
        }
    }
}
