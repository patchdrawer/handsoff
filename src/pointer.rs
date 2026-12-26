//! Clicks through the virtual pointer protocol, which KDE and GNOME don't have.

use std::time::SystemTime;

use smithay_client_toolkit::reexports::{
    client::{
        Connection, delegate_noop,
        globals::GlobalList,
        protocol::{wl_output::WlOutput, wl_pointer::ButtonState},
    },
    protocols_wlr::virtual_pointer::v1::client::{
        zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
        zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
    },
};

// From linux/input-event-codes.h
const BTN_LEFT: u32 = 0x110;

struct NoEvents;

delegate_noop!(NoEvents: ZwlrVirtualPointerManagerV1);
delegate_noop!(NoEvents: ZwlrVirtualPointerV1);

/// Has to exist for a moment before it clicks. Without a real mouse, apps first need to notice this one.
pub struct Pointer {
    connection: Connection,
    pointer: ZwlrVirtualPointerV1,
}

impl Pointer {
    pub fn new(
        connection: &Connection,
        globals: &GlobalList,
        output: Option<&WlOutput>,
    ) -> Result<Self, String> {
        let handle = connection.new_event_queue::<NoEvents>().handle();
        let manager: ZwlrVirtualPointerManagerV1 = globals
            .bind(&handle, 2..=2, ())
            .map_err(|e| format!("this desktop doesn't let other programs click: {e}"))?;
        let pointer = manager.create_virtual_pointer_with_output(None, output, &handle, ());
        connection.roundtrip().map_err(|e| e.to_string())?;
        Ok(Self {
            connection: connection.clone(),
            pointer,
        })
    }

    /// Clicks at `x` and `y` on an output of the given size.
    pub fn click(&self, (x, y): (u32, u32), (width, height): (u32, u32)) -> Result<(), String> {
        // Apps compare the times of clicks to detect double clicks, so only the difference matters
        let time = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |time| time.as_millis() as u32);
        self.pointer.motion_absolute(time, x, y, width, height);
        self.pointer.frame();
        for state in [ButtonState::Pressed, ButtonState::Released] {
            self.pointer.button(time, BTN_LEFT, state);
            self.pointer.frame();
        }
        self.connection.roundtrip().map_err(|e| e.to_string())?;
        Ok(())
    }
}
