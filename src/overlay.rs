//! Shows the grid above all windows, on any desktop with the layer shell protocol.

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_dispatch2, delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::client::{
        Connection, EventQueue, QueueHandle,
        globals::registry_queue_init,
        protocol::{
            wl_output::{Transform, WlOutput},
            wl_shm::Format,
            wl_surface::WlSurface,
        },
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};

use crate::{
    draw::draw,
    grid::{Grid, GridCommand},
    pointer::Pointer,
};

/// Applies a command to the grid, which is `None` while it is closed.
pub fn run(open: &mut Option<Overlay>, command: GridCommand) -> Result<(), String> {
    if command == GridCommand::Open {
        *open = None;
        *open = Some(Overlay::open()?);
        return Ok(());
    }
    // Closes the grid if the command fails
    let Some(mut overlay) = open.take() else {
        return Ok(());
    };
    match command {
        GridCommand::Click => return overlay.click(),
        GridCommand::Open | GridCommand::Cancel => return Ok(()),
        GridCommand::Zoom(number) => overlay.grid.zoom(number),
        GridCommand::Back => overlay.grid.back(),
    }
    overlay.state.draw(&mut overlay.queue, &overlay.grid)?;
    *open = Some(overlay);
    Ok(())
}

/// Disappears when dropped.
pub struct Overlay {
    grid: Grid,
    connection: Connection,
    pointer: Pointer,
    queue: EventQueue<State>,
    state: State,
}

impl Overlay {
    fn open() -> Result<Self, String> {
        let connection = Connection::connect_to_env()
            .map_err(|e| format!("could not connect to the Wayland desktop: {e}"))?;
        let (globals, mut queue) =
            registry_queue_init::<State>(&connection).map_err(|e| e.to_string())?;
        let handle = queue.handle();
        let unsupported = |e| format!("this desktop can't show the grid: {e}");
        let compositor = CompositorState::bind(&globals, &handle).map_err(unsupported)?;
        let layer_shell = LayerShell::bind(&globals, &handle).map_err(unsupported)?;
        let shm = Shm::bind(&globals, &handle).map_err(unsupported)?;

        let layer = layer_shell.create_layer_surface(
            &handle,
            compositor.create_surface(&handle),
            Layer::Overlay,
            Some("handsoff"),
            None,
        );
        layer.set_anchor(Anchor::all());
        layer.set_exclusive_zone(-1);
        // Clicks go through to the windows below
        let nowhere = Region::new(&compositor).map_err(|e| e.to_string())?;
        layer.set_input_region(Some(nowhere.wl_region()));
        layer.commit();

        let mut state = State {
            registry: RegistryState::new(&globals),
            outputs: OutputState::new(&globals, &handle),
            pool: SlotPool::new(1, &shm).map_err(|e| e.to_string())?,
            shm,
            layer,
            size: None,
            output: None,
            closed: false,
        };
        let size = loop {
            queue
                .blocking_dispatch(&mut state)
                .map_err(|e| e.to_string())?;
            if state.closed {
                return Err("the desktop closed the grid".to_owned());
            }
            if let Some(size) = state.size {
                break size;
            }
        };
        let grid = Grid::new(size);
        state.draw(&mut queue, &grid)?;
        let pointer = Pointer::new(&connection, &globals, state.output.as_ref())?;
        Ok(Self {
            grid,
            connection,
            pointer,
            queue,
            state,
        })
    }

    fn click(mut self) -> Result<(), String> {
        self.state.sync(&mut self.queue, &self.grid)?;
        drop(self.state);
        self.connection.roundtrip().map_err(|e| e.to_string())?;
        let screen = self.grid.screen();
        self.pointer
            .click(self.grid.area().center(), (screen.width, screen.height))
    }
}

struct State {
    registry: RegistryState,
    outputs: OutputState,
    shm: Shm,
    pool: SlotPool,
    layer: LayerSurface,
    size: Option<(u32, u32)>,
    output: Option<WlOutput>,
    closed: bool,
}

impl State {
    fn draw(&mut self, queue: &mut EventQueue<Self>, grid: &Grid) -> Result<(), String> {
        self.sync(queue, grid)?;
        let screen = grid.screen();
        let (width, height) = (screen.width.cast_signed(), screen.height.cast_signed());
        let (buffer, pixels) = self
            .pool
            .create_buffer(width, height, width * 4, Format::Argb8888)
            .map_err(|e| e.to_string())?;
        draw(pixels, grid);
        let surface = self.layer.wl_surface();
        buffer.attach_to(surface).map_err(|e| e.to_string())?;
        surface.damage_buffer(0, 0, width, height);
        surface.commit();
        self.sync(queue, grid)
    }

    /// Fails if the screen changed, because then the grid no longer fits.
    fn sync(&mut self, queue: &mut EventQueue<Self>, grid: &Grid) -> Result<(), String> {
        queue.roundtrip(self).map_err(|e| e.to_string())?;
        let screen = grid.screen();
        if self.closed || self.size != Some((screen.width, screen.height)) {
            return Err("the screen changed while the grid was open".to_owned());
        }
        Ok(())
    }
}

impl LayerShellHandler for State {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.closed = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        self.size = Some(configure.new_size);
    }
}

impl CompositorHandler for State {
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        output: &WlOutput,
    ) {
        self.output = Some(output.clone());
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &WlOutput,
    ) {
    }

    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: i32,
    ) {
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: u32) {}
}

impl OutputHandler for State {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
}

impl ShmHandler for State {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for State {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }

    registry_handlers![OutputState];
}

delegate_registry!(State);
delegate_dispatch2!(State);
