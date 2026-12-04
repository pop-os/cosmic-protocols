use cosmic_protocols::gamepad::v1::client::{
    zcosmic_gamepad_grab_v1, zcosmic_gamepad_manager_v1, zcosmic_gamepad_seat_v1,
    zcosmic_gamepad_v1,
};
use sctk::{
    error::GlobalError,
    registry::{GlobalProxy, RegistryState},
};
use std::{mem, sync::Mutex};
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum,
    protocol::{wl_seat, wl_surface},
};

use crate::GlobalData;

pub struct GamepadState {
    gamepad_manager: GlobalProxy<zcosmic_gamepad_manager_v1::ZcosmicGamepadManagerV1>,
}

impl GamepadState {
    pub fn new<D>(registry: &RegistryState, qh: &QueueHandle<D>) -> Self
    where
        D: Dispatch<zcosmic_gamepad_manager_v1::ZcosmicGamepadManagerV1, GlobalData> + 'static,
    {
        Self {
            gamepad_manager: GlobalProxy::from(registry.bind_one(qh, 1..=1, GlobalData)),
        }
    }

    pub fn get_gamepad_seat<D>(
        &self,
        seat: &wl_seat::WlSeat,
        qh: &QueueHandle<D>,
    ) -> Result<zcosmic_gamepad_seat_v1::ZcosmicGamepadSeatV1, GlobalError>
    where
        D: Dispatch<zcosmic_gamepad_seat_v1::ZcosmicGamepadSeatV1, GlobalData>,
        D: Dispatch<zcosmic_gamepad_v1::ZcosmicGamepadV1, GamepadData> + 'static,
    {
        Ok(self
            .gamepad_manager
            .get()?
            .get_gamepad_seat(seat, qh, GlobalData))
    }
}

pub enum GamepadEvent {
    Enter {
        serial: u32,
        surface: wl_surface::WlSurface,
    },
    Leave {
        serial: u32,
        surface: wl_surface::WlSurface,
    },
    Button {
        source: WEnum<zcosmic_gamepad_v1::Button>,
        state: WEnum<zcosmic_gamepad_v1::ButtonState>,
        utime: u64,
    },
    Pressure {
        source: WEnum<zcosmic_gamepad_v1::Button>,
        value: f64,
        utime: u64,
    },
    Axis {
        source: WEnum<zcosmic_gamepad_v1::Axis>,
        value: f64,
        utime: u64,
    },
    Touchpad {
        source: WEnum<zcosmic_gamepad_v1::Touchpad>,
        position: (f64, f64),
        utime: u64,
    },
}

pub struct DeviceInfo {
    pub name: String,
    pub uniq: String,
    pub vendor_id: u32,
    pub product_id: u32,
    pub theme: zcosmic_gamepad_v1::Theme,
    pub capabilities: Capabilities,
}

trait GamepadHandler: Sized {
    fn gamepad_added(
        &mut self,
        conn: &Connection,
        qh: &QueueHandle<Self>,
        gamepad: &zcosmic_gamepad_v1::ZcosmicGamepadV1,
        device_info: DeviceInfo,
        // TODO capabilities
    );

    fn gamepad_removed(
        &mut self,
        conn: &Connection,
        qh: &QueueHandle<Self>,
        gamepad: &zcosmic_gamepad_v1::ZcosmicGamepadV1,
    );

    fn gamepad_frame(
        &mut self,
        conn: &Connection,
        qh: &QueueHandle<Self>,
        gamepad: &zcosmic_gamepad_v1::ZcosmicGamepadV1,
        events: &[GamepadEvent],
    );
}

impl<D> Dispatch<zcosmic_gamepad_manager_v1::ZcosmicGamepadManagerV1, GlobalData, D>
    for GamepadState
where
    D: Dispatch<zcosmic_gamepad_manager_v1::ZcosmicGamepadManagerV1, GlobalData>,
{
    fn event(
        _state: &mut D,
        _proxy: &zcosmic_gamepad_manager_v1::ZcosmicGamepadManagerV1,
        _event: zcosmic_gamepad_manager_v1::Event,
        _: &GlobalData,
        _conn: &Connection,
        _qh: &QueueHandle<D>,
    ) {
        unreachable!()
    }
}

impl<D> Dispatch<zcosmic_gamepad_seat_v1::ZcosmicGamepadSeatV1, GlobalData, D> for GamepadState
where
    D: Dispatch<zcosmic_gamepad_seat_v1::ZcosmicGamepadSeatV1, GlobalData>,
    D: Dispatch<zcosmic_gamepad_v1::ZcosmicGamepadV1, GamepadData> + 'static,
{
    fn event(
        _state: &mut D,
        _proxy: &zcosmic_gamepad_seat_v1::ZcosmicGamepadSeatV1,
        event: zcosmic_gamepad_seat_v1::Event,
        _: &GlobalData,
        _conn: &Connection,
        _qh: &QueueHandle<D>,
    ) {
        match event {
            // Wait for device info to handle new gamepad
            zcosmic_gamepad_seat_v1::Event::GamepadAvailable { id: _ } => {}
            _ => unreachable!(),
        }
    }

    wayland_client::event_created_child!(D, zcosmic_gamepad_seat_v1::ZcosmicGamepadSeatV1, [
        zcosmic_gamepad_seat_v1::EVT_GAMEPAD_AVAILABLE_OPCODE => (zcosmic_gamepad_v1::ZcosmicGamepadV1, GamepadData::default()),
    ]);
}

#[derive(Default)]
pub struct Capabilities {
    pub button: Vec<zcosmic_gamepad_v1::Button>,
    pub axis: Vec<zcosmic_gamepad_v1::Axis>,
    pub touchpad: Vec<zcosmic_gamepad_v1::Touchpad>,
}

#[derive(Default)]
struct GamepadDataInner {
    pending_capabilities: Capabilities,
    pending: Vec<GamepadEvent>,
}

#[doc(hidden)]
#[derive(Default)]
pub struct GamepadData {
    inner: Mutex<GamepadDataInner>,
}

impl<D> Dispatch<zcosmic_gamepad_v1::ZcosmicGamepadV1, GamepadData, D> for GamepadState
where
    D: Dispatch<zcosmic_gamepad_v1::ZcosmicGamepadV1, GamepadData> + GamepadHandler,
{
    fn event(
        state: &mut D,
        gamepad: &zcosmic_gamepad_v1::ZcosmicGamepadV1,
        event: zcosmic_gamepad_v1::Event,
        data: &GamepadData,
        conn: &Connection,
        qh: &QueueHandle<D>,
    ) {
        let mut guard = data.inner.lock().unwrap();

        let event = match event {
            zcosmic_gamepad_v1::Event::ButtonCapability { button } => {
                if let WEnum::Value(button) = button {
                    guard.pending_capabilities.button.push(button);
                }
                return;
            }
            zcosmic_gamepad_v1::Event::AxisCapability { axis } => {
                if let WEnum::Value(axis) = axis {
                    guard.pending_capabilities.axis.push(axis);
                }
                return;
            }
            zcosmic_gamepad_v1::Event::TouchpadCapability { touchpad } => {
                if let WEnum::Value(touchpad) = touchpad {
                    guard.pending_capabilities.touchpad.push(touchpad);
                }
                return;
            }
            zcosmic_gamepad_v1::Event::DeviceInfo {
                name,
                uniq,
                vendor_id,
                product_id,
                theme,
            } => {
                let theme = match theme {
                    WEnum::Value(value) => value,
                    WEnum::Unknown(_) => zcosmic_gamepad_v1::Theme::None,
                };
                let device_info = DeviceInfo {
                    name,
                    uniq,
                    vendor_id,
                    product_id,
                    theme,
                    capabilities: mem::take(&mut guard.pending_capabilities),
                };
                drop(guard);
                state.gamepad_added(conn, qh, gamepad, device_info);
                return;
            }
            zcosmic_gamepad_v1::Event::Enter { serial, surface } => {
                GamepadEvent::Enter { serial, surface }
            }
            zcosmic_gamepad_v1::Event::Leave { serial, surface } => {
                GamepadEvent::Leave { serial, surface }
            }
            zcosmic_gamepad_v1::Event::Button {
                source,
                state,
                time_hi,
                time_lo,
            } => {
                let utime = ((time_hi as u64) << 32) | (time_lo as u64);
                GamepadEvent::Button {
                    source,
                    state,
                    utime,
                }
            }
            zcosmic_gamepad_v1::Event::Pressure {
                source,
                value,
                time_hi,
                time_lo,
            } => {
                let utime = ((time_hi as u64) << 32) | (time_lo as u64);
                GamepadEvent::Pressure {
                    source,
                    value,
                    utime,
                }
            }
            zcosmic_gamepad_v1::Event::Axis {
                source,
                value,
                time_hi,
                time_lo,
            } => {
                let utime = ((time_hi as u64) << 32) | (time_lo as u64);
                GamepadEvent::Axis {
                    source,
                    value,
                    utime,
                }
            }
            zcosmic_gamepad_v1::Event::Touchpad {
                source,
                x,
                y,
                time_hi,
                time_lo,
            } => {
                let utime = ((time_hi as u64) << 32) | (time_lo as u64);
                GamepadEvent::Touchpad {
                    source,
                    position: (x, y),
                    utime,
                }
            }
            zcosmic_gamepad_v1::Event::Frame => {
                let pending = mem::take(&mut guard.pending);
                drop(guard);
                if !pending.is_empty() {
                    state.gamepad_frame(conn, qh, gamepad, &pending);
                }
                return;
            }
            zcosmic_gamepad_v1::Event::Removed => {
                drop(guard);
                state.gamepad_removed(conn, qh, gamepad);
                gamepad.destroy();
                return;
            }
            _ => unreachable!(),
        };

        guard.pending.push(event);
    }
}

impl<D> Dispatch<zcosmic_gamepad_grab_v1::ZcosmicGamepadGrabV1, GlobalData, D> for GamepadState
where
    D: Dispatch<zcosmic_gamepad_grab_v1::ZcosmicGamepadGrabV1, GlobalData> + GamepadHandler,
{
    fn event(
        state: &mut D,
        gamepad: &zcosmic_gamepad_grab_v1::ZcosmicGamepadGrabV1,
        event: zcosmic_gamepad_grab_v1::Event,
        data: &GlobalData,
        conn: &Connection,
        qh: &QueueHandle<D>,
    ) {
        match event {
            zcosmic_gamepad_grab_v1::Event::Success => {
            }
            zcosmic_gamepad_grab_v1::Event::Ended => {
            }
            _ => todo!()
        }
    }
}

// TODO delgate dispatch
