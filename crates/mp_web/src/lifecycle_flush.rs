//! RAII browser visibilitychange/pagehide/beforeunload storage flush listeners.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use mp_runtime::GameApp;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Document, Event, Window};

use crate::error::WebError;
use crate::host_storage;
use crate::platform::BrowserPlatform;

type EventClosure = Closure<dyn FnMut(Event)>;

#[derive(Clone, Copy)]
enum FlushTarget {
    Window,
    Document,
}

/// Removes visibilitychange, pagehide, and beforeunload flush listeners on `Drop`.
pub(crate) struct LifecycleFlushListeners {
    window: Window,
    document: Option<Document>,
    listeners: Vec<(&'static str, FlushTarget, EventClosure)>,
    pending_hidden: Rc<Cell<bool>>,
    pending_unload: Rc<Cell<bool>>,
}

impl LifecycleFlushListeners {
    pub(crate) fn new(
        window: &Window,
        app: Rc<RefCell<GameApp>>,
        platform: BrowserPlatform,
    ) -> Result<Self, WebError> {
        let document = window.document();
        let pending_hidden = Rc::new(Cell::new(false));
        let pending_unload = Rc::new(Cell::new(false));
        let mut guard = Self {
            window: window.clone(),
            document: document.clone(),
            listeners: Vec::with_capacity(3),
            pending_hidden: Rc::clone(&pending_hidden),
            pending_unload: Rc::clone(&pending_unload),
        };
        if let Some(doc) = document {
            let app_ref = Rc::clone(&app);
            let plat = platform.clone();
            let flag = Rc::clone(&pending_hidden);
            let cb = Closure::wrap(Box::new(move |_event: Event| {
                if !doc.hidden() {
                    return;
                }
                if let Ok(mut app_mut) = app_ref.try_borrow_mut() {
                    let _ = host_storage::flush_storage_hidden(&mut app_mut, &plat);
                } else {
                    flag.set(true);
                }
            }) as Box<dyn FnMut(Event)>);
            guard.listen(FlushTarget::Document, "visibilitychange", cb)?;
        }
        {
            let app_ref = Rc::clone(&app);
            let plat = platform.clone();
            let hidden_flag = Rc::clone(&pending_hidden);
            let unload_flag = Rc::clone(&pending_unload);
            let cb = Closure::wrap(Box::new(move |event: Event| {
                let persisted = js_sys::Reflect::get(&event, &JsValue::from_str("persisted"))
                    .ok()
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false);
                if let Ok(mut app_mut) = app_ref.try_borrow_mut() {
                    let _ = if persisted {
                        host_storage::flush_storage_hidden(&mut app_mut, &plat)
                    } else {
                        host_storage::flush_storage_unload(&mut app_mut, &plat)
                    };
                } else if persisted {
                    hidden_flag.set(true);
                } else {
                    unload_flag.set(true);
                }
            }) as Box<dyn FnMut(Event)>);
            guard.listen(FlushTarget::Window, "pagehide", cb)?;
        }
        {
            let app_ref = app;
            let plat = platform;
            let unload_flag = pending_unload;
            let cb = Closure::wrap(Box::new(move |_event: Event| {
                if let Ok(mut app_mut) = app_ref.try_borrow_mut() {
                    let _ = host_storage::flush_storage_unload(&mut app_mut, &plat);
                } else {
                    unload_flag.set(true);
                }
            }) as Box<dyn FnMut(Event)>);
            guard.listen(FlushTarget::Window, "beforeunload", cb)?;
        }
        Ok(guard)
    }

    pub(crate) fn drain_deferred(
        &self,
        app: &mut GameApp,
        platform: &BrowserPlatform,
    ) -> Result<(), WebError> {
        let unload = self.pending_unload.replace(false);
        let hidden = self.pending_hidden.replace(false);
        if unload {
            host_storage::flush_storage_unload(app, platform)
        } else if hidden {
            host_storage::flush_storage_hidden(app, platform)
        } else {
            Ok(())
        }
    }

    fn listen(
        &mut self,
        target: FlushTarget,
        name: &'static str,
        closure: EventClosure,
    ) -> Result<(), WebError> {
        let callback = closure.as_ref().unchecked_ref();
        let result = match target {
            FlushTarget::Window => self.window.add_event_listener_with_callback(name, callback),
            FlushTarget::Document => match self.document.as_ref() {
                Some(doc) => doc.add_event_listener_with_callback(name, callback),
                None => return Ok(()),
            },
        };
        result.map_err(|error| {
            WebError::new(format!(
                "could not listen for {name}: {}",
                crate::dom::js_error(&error)
            ))
        })?;
        self.listeners.push((name, target, closure));
        Ok(())
    }
}

impl Drop for LifecycleFlushListeners {
    fn drop(&mut self) {
        for (name, target, closure) in self.listeners.drain(..) {
            let callback = closure.as_ref().unchecked_ref();
            match target {
                FlushTarget::Window => {
                    let _ = self
                        .window
                        .remove_event_listener_with_callback(name, callback);
                }
                FlushTarget::Document => {
                    if let Some(doc) = self.document.as_ref() {
                        let _ = doc.remove_event_listener_with_callback(name, callback);
                    }
                }
            }
        }
    }
}
