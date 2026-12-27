use std::ffi::c_void;
use std::rc::Rc;
use std::sync::mpsc::{self, TryRecvError};
use std::time::{Duration, Instant};

use image::imageops::{self, FilterType};
use image::{DynamicImage, ImageFormat, RgbImage, RgbaImage};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
  Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureAccess, GraphicsCaptureAccessKind,
  GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::{E_FAIL, HMODULE, HWND, POINT, RECT};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
  D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION,
  D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::{
  BITMAPINFO, BITMAPINFOHEADER, ClientToScreen, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
  DeleteObject, SelectObject,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, GetWindowDisplayAffinity, PW_RENDERFULLCONTENT};
use windows::core::{Error, IInspectable, Interface, Result, factory};

use super::super::patience::{Free, within};
use super::super::window::{place_in_sight, place_with_edges};
use super::super::{Area, Handle, Largest, Picture, Point, Stop, Trouble};
use super::tree::{common, from};
use super::whose::{drawn_scale, is_all_on_the_screen, is_on_the_usual_desktop};
use crate::tools::Image;
use crate::tools::picture::pack;

const FRAME: Duration = Duration::from_secs(1);
const CAPTURE: Duration = Duration::from_secs(3);
/// Or each picture would wait as long for what does not come.
const REST: Duration = Duration::from_secs(60);
const PRINT: Duration = Duration::from_secs(3);
/// In a field that has the focus a line blinks. It is two pixels wide, so it never covers more than two of these.
const TILE_WIDTH: usize = 4;
const TILE_HEIGHT: usize = 16;
const HIGHEST_CARET: usize = 7;
/// Some menus are as high as that.
const FARTHEST_MENU: i32 = 1500;
const WHITE: u32 = 0xffff_ffff;

#[derive(Default)]
pub struct Camera {
  gpu: Option<Rc<Gpu>>,
  has_asked: bool,
  rests_until: Option<Instant>,
  watching: Option<Watching>,
}

struct Watching {
  gpu: Rc<Gpu>,
  window: Handle,
  _item: GraphicsCaptureItem,
  pool: Direct3D11CaptureFramePool,
  session: GraphicsCaptureSession,
  _handler: TypedEventHandler<Direct3D11CaptureFramePool, IInspectable>,
  arrived: mpsc::Receiver<()>,
  last: Tiles,
}

impl Drop for Watching {
  fn drop(&mut self) {
    let _ = self.session.Close();
    let _ = self.pool.Close();
  }
}

struct Gpu {
  device: ID3D11Device,
  context: ID3D11DeviceContext,
  shared: IDirect3DDevice,
}

/// Each pixel is blue, green, red and how much it covers, from the lowest byte on.
#[derive(Clone, Debug, PartialEq)]
struct Shot {
  pixels: Vec<u32>,
  width: usize,
  height: usize,
}

pub struct Scene {
  /// Red, green, blue and 255.
  pixels: Vec<u32>,
  width: usize,
  height: usize,
  /// From that of the window.
  pub corner: Point,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tiles {
  tiles: Vec<u32>,
  columns: usize,
  size: (usize, usize),
  corner: Point,
}

#[derive(Debug, PartialEq)]
pub enum Compared {
  Same,
  /// So little that it can be the line that blinks in a field, or a single digit.
  MayBlink,
  Other,
}

pub enum NoPicture {
  /// As password managers and players of films do it.
  Kept,
  Failed,
}

impl Camera {
  /// Starts watching `window` once, and after that says whether a frame since the last call looks different.
  /// `None` if it cannot watch, and then something else has to be asked.
  pub fn watching(&mut self, window: Handle, stop: &Stop) -> std::result::Result<Option<bool>, Trouble> {
    let same = self.watching.as_ref().is_some_and(|watching| watching.window == window);
    if !same {
      self.watching = None;
      let is_resting = self.rests_until.is_some_and(|until| Instant::now() < until);
      if is_resting || is_kept(window) || !is_on_the_usual_desktop() || !is_all_on_the_screen(window) {
        return Ok(None);
      }
      let gpu = match &self.gpu {
        Some(gpu) => gpu.clone(),
        None => {
          let Ok(gpu) = Gpu::new() else {
            return Ok(None);
          };
          let gpu = Rc::new(gpu);
          self.gpu = Some(gpu.clone());
          gpu
        }
      };
      let Some(watching) = Watching::start(gpu, window, stop)? else {
        if stop.check().is_ok() {
          self.rests_until = Some(Instant::now() + REST);
        }
        return Ok(None);
      };
      self.watching = Some(watching);
      return Ok(Some(false));
    }
    let watching = self.watching.as_mut().expect("it is there");
    match watching.poll(stop)? {
      Some(changed) => Ok(Some(changed)),
      None => {
        self.watching = None;
        Ok(None)
      }
    }
  }

  /// The latest tiles of the open watch of `window`, and closes it.
  pub fn watching_tiles(&mut self, window: Handle, stop: &Stop) -> std::result::Result<Option<Tiles>, Trouble> {
    let same = self.watching.as_ref().is_some_and(|watching| watching.window == window);
    if !same {
      return Ok(None);
    }
    let watching = self.watching.as_mut().expect("it is there");
    let tiles = watching.current(stop)?;
    self.watching = None;
    Ok(tiles)
  }

  pub fn take(
    &mut self,
    window: Handle,
    popups_front_first: &[Handle],
    stop: &Stop,
  ) -> std::result::Result<Scene, NoPicture> {
    self.watching = None;
    let at = place_in_sight(window);
    let own = self.shoot(window, stop)?;
    let mut shots = vec![(at, own)];
    let near = popups_front_first
      .iter()
      .rev()
      .filter(|popup| is_near(at, place_in_sight(**popup)));
    let began = Instant::now();
    for popup in near.take_while(|_| began.elapsed() < PRINT) {
      // A menu that has just closed is not worth a picture without the rest.
      if let Ok(shot) = self.shoot(*popup, stop) {
        shots.push((place_in_sight(*popup), shot));
      }
    }
    Ok(put_together(at, &shots))
  }

  fn shoot(&mut self, window: Handle, stop: &Stop) -> std::result::Result<Shot, NoPicture> {
    if is_kept(window) {
      return Err(NoPicture::Kept);
    }
    let inner = inner(window);
    let mut frame = || self.frame(window, stop);
    let mut print = || print(window, stop);
    // Windows lets nothing be drawn beyond the edge of the screen, unless it asks for it as `PrintWindow` does.
    let ways: [&mut dyn FnMut() -> Option<Shot>; 2] = match is_all_on_the_screen(window) {
      true => [&mut frame, &mut print],
      false => [&mut print, &mut frame],
    };
    first_with_something(ways, inner).ok_or(NoPicture::Failed)
  }

  fn frame(&mut self, window: Handle, stop: &Stop) -> Option<Shot> {
    let rests = self.rests_until.is_some_and(|until| Instant::now() < until);
    // On any other desktop Windows cannot start what captures for us, and tries it for two minutes. Until then every program
    // waits that needs COM.
    if rests || !is_on_the_usual_desktop() {
      return None;
    }
    let (gpu, has_asked) = (Free::new(self.gpu.take()), std::mem::replace(&mut self.has_asked, true));
    let taken = within(CAPTURE, stop, move || {
      if !has_asked {
        // Without this Windows may draw a yellow border around the window. Of a program like ours it asks nobody.
        let asked = GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless);
        let _ = asked.and_then(|asked| asked.join());
      }
      // After an error the graphics card may have been reset, and then this one is of no use any more.
      let gpu = gpu.take().map_or_else(|| Gpu::new().map(Rc::new), Ok);
      Free::new(gpu.and_then(|gpu| Ok((gpu.frame(window)?, gpu))))
    });
    let Some(taken) = taken else {
      // Whoever was not waited for until the end is not slow.
      if stop.check().is_ok() {
        self.rests_until = Some(Instant::now() + REST);
      }
      return None;
    };
    let (shot, gpu) = taken.take().ok()?;
    self.gpu = Some(gpu);
    Some(shot)
  }
}

type Opened = (
  GraphicsCaptureItem,
  Direct3D11CaptureFramePool,
  GraphicsCaptureSession,
  TypedEventHandler<Direct3D11CaptureFramePool, IInspectable>,
  mpsc::Receiver<()>,
);

impl Gpu {
  fn new() -> Result<Self> {
    let make = |driver| {
      let (mut device, mut context) = (None, None);
      // SAFETY: both outlive the call.
      unsafe {
        D3D11CreateDevice(
          None,
          driver,
          HMODULE::default(),
          D3D11_CREATE_DEVICE_BGRA_SUPPORT,
          None,
          D3D11_SDK_VERSION,
          Some(&mut device),
          None,
          Some(&mut context),
        )?;
      }
      let is_there = || Error::from(E_FAIL);
      Ok::<_, Error>((device.ok_or_else(is_there)?, context.ok_or_else(is_there)?))
    };
    // A PC without a graphics card draws with its processor.
    let (device, context) = make(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| make(D3D_DRIVER_TYPE_WARP))?;
    let inner: IDXGIDevice = device.cast()?;
    // SAFETY: it only asks for another side of the same device.
    let shared = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&inner) }?.cast()?;
    Ok(Self {
      device,
      context,
      shared,
    })
  }

  fn open(&self, window: Handle) -> Result<Opened> {
    let makes: IGraphicsCaptureItemInterop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    // SAFETY: a window that is gone is an error like any other.
    let item: GraphicsCaptureItem = unsafe { makes.CreateForWindow(window.into()) }?;
    let format = DirectXPixelFormat::B8G8R8A8UIntNormalized;
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&self.shared, format, 1, item.Size()?)?;
    let session = pool.CreateCaptureSession(&item)?;
    // Windows 10 has no such setting, and there the border shows for a moment.
    let _ = session.SetIsBorderRequired(false);
    let _ = session.SetIsCursorCaptureEnabled(false);
    let (tell, arrived) = mpsc::channel();
    let handler = TypedEventHandler::new(move |_, _| {
      let _ = tell.send(());
      Ok(())
    });
    pool.FrameArrived(&handler)?;
    session.StartCapture()?;
    Ok((item, pool, session, handler, arrived))
  }

  fn frame(&self, window: Handle) -> Result<Shot> {
    let (_item, pool, session, _handler, arrived) = self.open(window)?;
    let is_there = arrived.recv_timeout(FRAME).is_ok();
    let shot = match is_there {
      true => pool.TryGetNextFrame().and_then(|frame| self.read(&frame)),
      false => Err(E_FAIL.into()),
    };
    let _ = session.Close();
    let _ = pool.Close();
    shot
  }

  fn read(&self, frame: &Direct3D11CaptureFrame) -> Result<Shot> {
    let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
    let size = frame.ContentSize()?;
    // SAFETY: the rows are read while they are mapped, and only as far as they go.
    unsafe {
      let drawn: ID3D11Texture2D = access.GetInterface()?;
      let mut about = D3D11_TEXTURE2D_DESC::default();
      drawn.GetDesc(&mut about);
      let copy = D3D11_TEXTURE2D_DESC {
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        MiscFlags: 0,
        ..about
      };
      let mut to = None;
      self.device.CreateTexture2D(&copy, None, Some(&mut to))?;
      let to = to.ok_or_else(|| Error::from(E_FAIL))?;
      self.context.CopyResource(&to, &drawn);
      let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
      self.context.Map(&to, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
      let width = about.Width.min(size.Width.max(0) as u32) as usize;
      let height = about.Height.min(size.Height.max(0) as u32) as usize;
      let mut pixels = Vec::with_capacity(width * height);
      for row in 0..height {
        let start = mapped.pData.cast::<u8>().add(row * mapped.RowPitch as usize);
        pixels.extend_from_slice(std::slice::from_raw_parts(start.cast::<u32>(), width));
      }
      self.context.Unmap(&to, 0);
      Ok(Shot { pixels, width, height })
    }
  }
}

impl Watching {
  fn start(gpu: Rc<Gpu>, window: Handle, stop: &Stop) -> std::result::Result<Option<Self>, Trouble> {
    let Ok((item, pool, session, handler, arrived)) = gpu.open(window) else {
      return Ok(None);
    };
    let deadline = Instant::now() + FRAME;
    let last = loop {
      stop.check()?;
      if let Ok(()) = arrived.try_recv()
        && let Ok(frame) = pool.TryGetNextFrame()
        && let Ok(shot) = gpu.read(&frame)
      {
        let at = place_in_sight(window);
        break put_together(at, &[(at, shot)]).tiles();
      }
      if Instant::now() >= deadline {
        return Ok(None);
      }
      match arrived.recv_timeout(Duration::from_millis(50)) {
        Ok(()) => {}
        Err(mpsc::RecvTimeoutError::Timeout) => {}
        Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(None),
      }
    };
    Ok(Some(Self {
      gpu,
      window,
      _item: item,
      pool,
      session,
      _handler: handler,
      arrived,
      last,
    }))
  }

  fn latest(&self, stop: &Stop) -> std::result::Result<Option<Option<Tiles>>, Trouble> {
    stop.check()?;
    let mut any = false;
    loop {
      match self.arrived.try_recv() {
        Ok(()) => any = true,
        Err(TryRecvError::Empty) => break,
        Err(TryRecvError::Disconnected) => return Ok(None),
      }
    }
    if !any {
      return Ok(Some(None));
    }
    let Ok(frame) = self.pool.TryGetNextFrame() else {
      return Ok(Some(None));
    };
    let Ok(shot) = self.gpu.read(&frame) else {
      return Ok(None);
    };
    let at = place_in_sight(self.window);
    Ok(Some(Some(put_together(at, &[(at, shot)]).tiles())))
  }

  fn poll(&mut self, stop: &Stop) -> std::result::Result<Option<bool>, Trouble> {
    let Some(tiles) = self.latest(stop)? else {
      return Ok(None);
    };
    let Some(tiles) = tiles else {
      return Ok(Some(false));
    };
    let changed = self.last.differ(&tiles);
    self.last = tiles;
    Ok(Some(changed))
  }

  fn current(&mut self, stop: &Stop) -> std::result::Result<Option<Tiles>, Trouble> {
    let Some(tiles) = self.latest(stop)? else {
      return Ok(None);
    };
    if let Some(tiles) = tiles {
      self.last = tiles;
    }
    Ok(Some(self.last.clone()))
  }
}

/// What is far away would make a picture of mostly nothing. Its controls are listed all the same.
fn is_near(window: Area, popup: Area) -> bool {
  let around = Area {
    x: window.x - FARTHEST_MENU,
    y: window.y - FARTHEST_MENU,
    width: window.width + 2 * FARTHEST_MENU,
    height: window.height + 2 * FARTHEST_MENU,
  };
  common(around, popup) == Some(popup)
}

fn is_kept(window: Handle) -> bool {
  let mut affinity = 0;
  // SAFETY: the value outlives the call.
  let asked = unsafe { GetWindowDisplayAffinity(window.into(), &mut affinity) };
  asked.is_ok() && affinity != 0
}

/// Without the title bar, for Windows draws that one, whatever becomes of the rest.
fn inner(window: Handle) -> Area {
  let (mut size, mut corner) = (RECT::default(), POINT::default());
  // SAFETY: both outlive the calls.
  let is_known =
    unsafe { GetClientRect(window.into(), &mut size).is_ok() && ClientToScreen(window.into(), &mut corner).as_bool() };
  let outer = place_in_sight(window);
  let inner = Area {
    x: corner.x,
    y: corner.y,
    width: size.right,
    height: size.bottom,
  };
  let corner = Point { x: outer.x, y: outer.y };
  from(common(inner, outer).filter(|_| is_known).unwrap_or(outer), corner)
}

/// The app itself is asked to draw, so it can take as long as the app wants.
fn print(window: Handle, stop: &Stop) -> Option<Shot> {
  let (whole, seen) = (place_with_edges(window), place_in_sight(window));
  let scale = drawn_scale(window);
  let side = |side: i32| (side as f32 * scale).round() as i32;
  let (width, height) = (side(whole.width), side(whole.height));
  let shot = within(PRINT, stop, move || printed(window.into(), width, height))??;
  let shot = shot.enlarged(whole.width, whole.height)?;
  let part = common(whole, seen)?;
  shot.part(from(part, Point { x: whole.x, y: whole.y }))
}

fn printed(window: HWND, width: i32, height: i32) -> Option<Shot> {
  if width <= 0 || height <= 0 {
    return None;
  }
  let info = BITMAPINFO {
    bmiHeader: BITMAPINFOHEADER {
      biSize: size_of::<BITMAPINFOHEADER>() as u32,
      biWidth: width,
      // From above.
      biHeight: -height,
      biPlanes: 1,
      biBitCount: 32,
      ..Default::default()
    },
    ..Default::default()
  };
  let mut bits: *mut c_void = std::ptr::null_mut();
  // SAFETY: the pixels are read before their bitmap is deleted, and they are as many as were asked for.
  unsafe {
    let canvas = CreateCompatibleDC(None);
    let Ok(bitmap) = CreateDIBSection(Some(canvas), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
      let _ = DeleteDC(canvas);
      return None;
    };
    let before = SelectObject(canvas, bitmap.into());
    let (width, height) = (width as usize, height as usize);
    // At the edge, where the window can be made larger, nothing is drawn.
    std::slice::from_raw_parts_mut(bits.cast::<u32>(), width * height).fill(WHITE);
    let is_drawn = PrintWindow(window, canvas, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)).as_bool();
    let pixels = is_drawn.then(|| {
      let pixels = std::slice::from_raw_parts(bits.cast::<u32>(), width * height);
      // What is drawn like this says nothing of how much it covers.
      pixels.iter().map(|pixel| pixel | 0xff00_0000).collect()
    });
    SelectObject(canvas, before);
    let _ = DeleteObject(bitmap.into());
    let _ = DeleteDC(canvas);
    pixels.map(|pixels| Shot { pixels, width, height })
  }
}

/// A picture in one colour is most often one that did not come about. But a window can also be empty.
fn first_with_something(ways: [&mut dyn FnMut() -> Option<Shot>; 2], inner: Area) -> Option<Shot> {
  let mut empty = None;
  for way in ways {
    match way() {
      Some(shot) if shot.is_empty(inner) => {
        empty.get_or_insert(shot);
      }
      Some(shot) => return Some(shot),
      None => {}
    }
  }
  empty
}

impl Shot {
  fn area(&self) -> Area {
    Area {
      x: 0,
      y: 0,
      width: self.width as i32,
      height: self.height as i32,
    }
  }

  fn rows(&self, area: Area) -> impl Iterator<Item = &[u32]> {
    let area = common(area, self.area()).unwrap_or_default();
    let columns = area.x as usize..(area.x + area.width) as usize;
    let rows = area.y as usize..(area.y + area.height) as usize;
    rows.map(move |row| &self.pixels[row * self.width..][columns.clone()])
  }

  fn part(&self, area: Area) -> Option<Self> {
    if area == self.area() {
      return Some(self.clone());
    }
    let area = common(area, self.area())?;
    Some(Self {
      pixels: self.rows(area).flatten().copied().collect(),
      width: area.width as usize,
      height: area.height as usize,
    })
  }

  fn enlarged(self, width: i32, height: i32) -> Option<Self> {
    let (width, height) = (width.max(1) as u32, height.max(1) as u32);
    if (self.width, self.height) == (width as usize, height as usize) {
      return Some(self);
    }
    let bytes = self.pixels.iter().flat_map(|pixel| pixel.to_le_bytes()).collect();
    let image = RgbaImage::from_raw(self.width as u32, self.height as u32, bytes)?;
    let image = imageops::resize(&image, width, height, FilterType::Triangle);
    Some(Self {
      pixels: image.pixels().map(|pixel| u32::from_le_bytes(pixel.0)).collect(),
      width: width as usize,
      height: height as usize,
    })
  }

  fn is_empty(&self, inner: Area) -> bool {
    let mut rows = self.rows(inner);
    let Some(first) = rows.next().and_then(|row| row.first()) else {
      return true;
    };
    self.rows(inner).all(|row| row.iter().all(|pixel| pixel == first))
  }
}

fn put_together(window: Area, shots_from_below: &[(Area, Shot)]) -> Scene {
  let right = shots_from_below
    .iter()
    .map(|(at, _)| at.x + at.width)
    .max()
    .unwrap_or(0);
  let bottom = shots_from_below
    .iter()
    .map(|(at, _)| at.y + at.height)
    .max()
    .unwrap_or(0);
  let left = shots_from_below.iter().map(|(at, _)| at.x).min().unwrap_or(0);
  let top = shots_from_below.iter().map(|(at, _)| at.y).min().unwrap_or(0);
  let (width, height) = ((right - left).max(1) as usize, (bottom - top).max(1) as usize);
  let mut pixels = vec![WHITE; width * height];
  for (at, shot) in shots_from_below {
    let place = common(
      from(*at, Point { x: left, y: top }),
      Area {
        x: 0,
        y: 0,
        width: width as i32,
        height: height as i32,
      },
    );
    let Some(place) = place else { continue };
    let rows = shot.pixels.chunks_exact(shot.width.max(1)).take(place.height as usize);
    for (row, colours) in rows.enumerate() {
      let start = (place.y as usize + row) * width + place.x as usize;
      let to = &mut pixels[start..start + (place.width as usize).min(shot.width)];
      for (to, colour) in to.iter_mut().zip(colours) {
        *to = over(*colour, *to);
      }
    }
  }
  Scene {
    pixels,
    width,
    height,
    corner: Point {
      x: left - window.x,
      y: top - window.y,
    },
  }
}

/// The colour that comes is multiplied already with how much it covers, and its red and blue change places.
fn over(colour: u32, below: u32) -> u32 {
  let covers = colour >> 24;
  let turned = 0xff00_0000 | colour & 0x0000_ff00 | (colour >> 16) & 0xff | (colour & 0xff) << 16;
  if covers == 255 {
    return turned;
  }
  let mixed = [0, 8, 16].map(|at| {
    let left = (below >> at & 0xff) * (255 - covers) / 255;
    ((turned >> at & 0xff) + left).min(255) << at
  });
  0xff00_0000 | mixed[0] | mixed[1] | mixed[2]
}

impl Scene {
  pub fn tiles(&self) -> Tiles {
    let columns = self.width.div_ceil(TILE_WIDTH);
    let mut tiles = vec![0u32; columns * self.height.div_ceil(TILE_HEIGHT)];
    for (row, pixels) in self.pixels.chunks_exact(self.width).enumerate() {
      let tiles = &mut tiles[row / TILE_HEIGHT * columns..][..columns];
      for (tile, pixels) in tiles.iter_mut().zip(pixels.chunks(TILE_WIDTH)) {
        for pixel in pixels {
          *tile = (tile.rotate_left(5) ^ pixel).wrapping_mul(0x9e37_79b1);
        }
      }
    }
    Tiles {
      tiles,
      columns,
      size: (self.width, self.height),
      corner: self.corner,
    }
  }

  pub fn picture(self, largest: Largest) -> std::result::Result<Picture, Trouble> {
    let failed = |why: &dyn std::fmt::Display| Trouble::Refused(format!("The picture could not be made: {why}."));
    let (width, height) = (self.width as u32, self.height as u32);
    let mut bytes = Vec::with_capacity(self.pixels.len() * 3);
    for pixel in &self.pixels {
      let [red, green, blue, _] = pixel.to_le_bytes();
      bytes.extend_from_slice(&[red, green, blue]);
    }
    let image = RgbImage::from_raw(width, height, bytes).ok_or_else(|| failed(&"its size is wrong"))?;
    let mut image = DynamicImage::from(image);
    let fits = fit(width, height, largest);
    if fits != (width, height) {
      image = image.resize_exact(fits.0, fits.1, FilterType::Lanczos3);
    }
    let (format, bytes) = pack(image, ImageFormat::Png).map_err(|error| failed(&error))?;
    Ok(Picture {
      image: Image {
        media_type: format.to_mime_type().into(),
        bytes: bytes.into(),
      },
      width: fits.0,
      height: fits.1,
    })
  }
}

fn fit(width: u32, height: u32, largest: Largest) -> (u32, u32) {
  let (wide, high) = (f64::from(width), f64::from(height));
  let by_side = f64::from(largest.side) / wide.max(high);
  let by_pixels = (f64::from(largest.pixels) / (wide * high)).sqrt();
  let scale = by_side.min(by_pixels);
  if scale >= 1.0 {
    return (width, height);
  }
  // The scale is rounded: 582 * (300 / 582) is a little less than 300.
  let side = |side: f64| ((side * scale + 1e-6) as u32).max(1);
  (side(wide), side(high))
}

impl Tiles {
  /// Not if only a line blinks in a field, or no window would ever be at rest.
  pub fn differ(&self, other: &Self) -> bool {
    if (self.size, self.corner) != (other.size, other.corner) {
      return true;
    }
    let changed = self.tiles.iter().zip(&other.tiles).enumerate();
    let changed = changed.filter(|(_, (one, other))| one != other).map(|(at, _)| at);
    let places: Vec<_> = changed.map(|at| (at % self.columns, at / self.columns)).collect();
    let span = |of: fn(&(usize, usize)) -> usize| {
      let least = places.iter().map(of).min().unwrap_or(0);
      places.iter().map(of).max().unwrap_or(0) - least + 1
    };
    !places.is_empty() && (span(|place| place.0) > 2 || span(|place| place.1) > HIGHEST_CARET)
  }

  pub fn compare(&self, other: &Self, part_of_the_window: Area) -> Compared {
    if self.corner != other.corner {
      return Compared::Other;
    }
    let part = from(part_of_the_window, self.corner);
    let inside = |of: &Self| {
      let all = Area {
        x: 0,
        y: 0,
        width: of.size.0 as i32,
        height: of.size.1 as i32,
      };
      common(part, all)
    };
    let Some(area) = inside(self).filter(|area| inside(other) == Some(*area)) else {
      return Compared::Other;
    };
    let columns = area.x as usize / TILE_WIDTH..=(area.x + area.width - 1) as usize / TILE_WIDTH;
    let rows = area.y as usize / TILE_HEIGHT..=(area.y + area.height - 1) as usize / TILE_HEIGHT;
    let cut = |of: &Self| -> Vec<u32> {
      let tiles = rows
        .clone()
        .flat_map(|row| columns.clone().map(move |column| (row, column)));
      tiles.map(|(row, column)| of.tiles[row * of.columns + column]).collect()
    };
    let cut_out = |of: &Self| Self {
      tiles: cut(of),
      columns: columns.clone().count(),
      size: (0, 0),
      corner: Point::default(),
    };
    let (one, other) = (cut_out(self), cut_out(other));
    match one == other {
      true => Compared::Same,
      false if one.differ(&other) => Compared::Other,
      false => Compared::MayBlink,
    }
  }

  pub fn place_in_the_window(&self, in_the_picture: Point, (width, height): (u32, u32)) -> Option<Point> {
    let is_in = (0..width as i32).contains(&in_the_picture.x) && (0..height as i32).contains(&in_the_picture.y);
    let back = |at: i32, small: u32, large: usize| ((f64::from(at) + 0.5) * large as f64 / f64::from(small)) as i32;
    is_in.then(|| Point {
      x: back(in_the_picture.x, width, self.size.0) + self.corner.x,
      y: back(in_the_picture.y, height, self.size.1) + self.corner.y,
    })
  }
}

#[cfg(test)]
mod tests {
  use std::cell::Cell;

  use windows::Win32::Foundation::{COLORREF, SIZE};
  use windows::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION};
  use windows::Win32::System::Com::CoIncrementMTAUsage;
  use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, SW_SHOWNOACTIVATE, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
  };
  use windows::core::w;

  use super::*;

  const RED: u32 = 0xffff_0000;
  const BLACK: u32 = 0xff00_0000;

  fn area(x: i32, y: i32, width: i32, height: i32) -> Area {
    Area { x, y, width, height }
  }

  fn plain(colour: u32, width: usize, height: usize) -> Shot {
    Shot {
      pixels: vec![colour; width * height],
      width,
      height,
    }
  }

  fn scene(shot: Shot) -> Scene {
    let at = area(0, 0, shot.width as i32, shot.height as i32);
    put_together(at, &[(at, shot)])
  }

  /// Left of all screens, and nothing of it can take the focus.
  fn hidden_window() -> HWND {
    hidden_window_of(RED)
  }

  fn hidden_window_of(colour: u32) -> HWND {
    let more = WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
    let title = w!("simpleharness test");
    let (at, size) = (POINT { x: -9000, y: -9000 }, SIZE { cx: 40, cy: 20 });
    let info = BITMAPINFO {
      bmiHeader: BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: size.cx,
        biHeight: -size.cy,
        biPlanes: 1,
        biBitCount: 32,
        ..Default::default()
      },
      ..Default::default()
    };
    let blend = BLENDFUNCTION {
      BlendOp: AC_SRC_OVER as u8,
      SourceConstantAlpha: 255,
      AlphaFormat: AC_SRC_ALPHA as u8,
      ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    // SAFETY: all that is pointed to outlives the calls, and the bitmap is as large as is written.
    unsafe {
      let window = CreateWindowExW(
        more,
        w!("STATIC"),
        title,
        WS_POPUP,
        at.x,
        at.y,
        size.cx,
        size.cy,
        None,
        None,
        None,
        None,
      );
      let window = window.unwrap();
      let canvas = CreateCompatibleDC(None);
      let bitmap = CreateDIBSection(Some(canvas), &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
      let before = SelectObject(canvas, bitmap.into());
      std::slice::from_raw_parts_mut(bits.cast::<u32>(), (size.cx * size.cy) as usize).fill(colour);
      let from = POINT::default();
      let (at, size, from) = (Some(&raw const at), Some(&raw const size), Some(&raw const from));
      let blend = Some(&raw const blend);
      UpdateLayeredWindow(
        window,
        None,
        at,
        size,
        Some(canvas),
        from,
        COLORREF(0),
        blend,
        ULW_ALPHA,
      )
      .unwrap();
      SelectObject(canvas, before);
      let _ = DeleteObject(bitmap.into());
      let _ = DeleteDC(canvas);
      let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
      window
    }
  }

  fn repaint_hidden(window: HWND, colour: u32) {
    let (at, size) = (POINT { x: -9000, y: -9000 }, SIZE { cx: 40, cy: 20 });
    let info = BITMAPINFO {
      bmiHeader: BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: size.cx,
        biHeight: -size.cy,
        biPlanes: 1,
        biBitCount: 32,
        ..Default::default()
      },
      ..Default::default()
    };
    let blend = BLENDFUNCTION {
      BlendOp: AC_SRC_OVER as u8,
      SourceConstantAlpha: 255,
      AlphaFormat: AC_SRC_ALPHA as u8,
      ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    // SAFETY: all that is pointed to outlives the calls, and the bitmap is as large as is written.
    unsafe {
      let canvas = CreateCompatibleDC(None);
      let bitmap = CreateDIBSection(Some(canvas), &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
      let before = SelectObject(canvas, bitmap.into());
      std::slice::from_raw_parts_mut(bits.cast::<u32>(), (size.cx * size.cy) as usize).fill(colour);
      let from = POINT::default();
      let (at, size, from) = (Some(&raw const at), Some(&raw const size), Some(&raw const from));
      let blend = Some(&raw const blend);
      UpdateLayeredWindow(
        window,
        None,
        at,
        size,
        Some(canvas),
        from,
        COLORREF(0),
        blend,
        ULW_ALPHA,
      )
      .unwrap();
      SelectObject(canvas, before);
      let _ = DeleteObject(bitmap.into());
      let _ = DeleteDC(canvas);
    }
  }

  #[test]
  fn look_does_not_take_an_old_picture_of_a_covered_window() {
    // SAFETY: it lasts as long as the program.
    unsafe { CoIncrementMTAUsage() }.unwrap();
    let below = hidden_window();
    let over = hidden_window_of(0xffff_0000 | 0x0000_00ff);
    let shot = Camera::default().frame(below.into(), &Stop::never()).unwrap();
    let middle = shot.pixels[shot.pixels.len() / 2];
    assert_eq!(middle, RED);
    repaint_hidden(below, 0xff00_ff00);
    let shot = Camera::default().frame(below.into(), &Stop::never()).unwrap();
    let middle = shot.pixels[shot.pixels.len() / 2];
    // SAFETY: both belong to this thread.
    unsafe {
      let _ = DestroyWindow(over);
      let _ = DestroyWindow(below);
    }
    assert_eq!(middle, 0xff00_ff00);
  }

  #[test]
  fn look_takes_what_a_window_has_given_to_be_drawn() {
    // SAFETY: it lasts as long as the program.
    unsafe { CoIncrementMTAUsage() }.unwrap();
    let window = hidden_window();
    let began = Instant::now();
    let shot = loop {
      match Camera::default().frame(window.into(), &Stop::never()) {
        // On a busy computer it takes longer than the camera waits.
        None if began.elapsed() < Duration::from_secs(60) => {}
        shot => break shot,
      }
    };
    // SAFETY: this thread has made it.
    unsafe { DestroyWindow(window) }.unwrap();
    let shot = shot.unwrap();
    assert!(shot.width > 10 && shot.height > 5);
    assert_eq!(shot.pixels[shot.pixels.len() / 2], RED);
  }

  #[test]
  fn look_takes_the_other_way_if_a_picture_is_empty() {
    let mut drawn = plain(BLACK, 8, 8);
    drawn.pixels[60] = RED;
    let mut only_the_title = plain(BLACK, 8, 8);
    only_the_title.pixels[0] = RED;
    let inner = area(0, 2, 8, 6);
    let asked = Cell::new(0);
    let first = |ways: [Option<&Shot>; 2]| {
      asked.set(0);
      let give = |way: usize| {
        asked.set(asked.get() + 1);
        ways[way].cloned()
      };
      first_with_something([&mut || give(0), &mut || give(1)], inner)
    };
    assert!(first([Some(&only_the_title), Some(&drawn)]) == Some(drawn.clone()));
    assert!(first([None, Some(&drawn)]) == Some(drawn.clone()));
    assert_eq!(asked.get(), 2);
    assert!(first([Some(&drawn), None]) == Some(drawn));
    assert_eq!(asked.get(), 1);
    // It may really be empty.
    assert!(first([Some(&only_the_title), None]) == Some(only_the_title));
    assert!(first([None, None]).is_none());
  }

  #[test]
  fn look_puts_a_menu_over_its_window() {
    let window = area(100, 100, 10, 10);
    let shots = [
      (window, plain(RED, 10, 10)),
      (area(95, 105, 10, 10), plain(0x8000_0080, 10, 10)),
    ];
    let scene = put_together(window, &shots);
    assert_eq!((scene.width, scene.height), (15, 15));
    assert_eq!((scene.corner.x, scene.corner.y), (-5, 0));
    let at = |x: usize, y: usize| scene.pixels[y * scene.width + x].to_le_bytes();
    assert_eq!(at(14, 0), [255, 0, 0, 255]);
    assert_eq!(at(0, 0), [255; 4]);
    // Half of what is below can be seen through it.
    assert_eq!(at(7, 7), [127, 0, 128, 255]);
    assert_eq!(at(0, 14), [127, 127, 255, 255]);
    assert!(is_near(window, area(95, 105, 10, 10)) && !is_near(window, area(9000, 105, 10, 10)));
  }

  #[test]
  fn look_makes_a_picture_as_large_as_asked() {
    let largest = |side, pixels| Largest { side, pixels };
    assert_eq!(fit(800, 600, largest(1000, 1_000_000)), (800, 600));
    assert_eq!(fit(4000, 2000, largest(1000, 10_000_000)), (1000, 500));
    assert_eq!(fit(582, 400, largest(300, 1_000_000)), (300, 206));
    let (width, height) = fit(4000, 2000, largest(4000, 80_000));
    assert!(width * height <= 80_000 && width == 400, "{width} x {height}");
    assert_eq!(fit(4000, 1, largest(100, 100)), (100, 1));
    let picture = scene(plain(RED, 40, 20)).picture(largest(20, 1000)).unwrap();
    let image = image::load_from_memory(&picture.image.bytes).unwrap().into_rgb8();
    assert_eq!((picture.width, picture.height), (20, 10));
    assert_eq!((image.dimensions(), image.get_pixel(5, 5).0), ((20, 10), [255, 0, 0]));
  }

  #[test]
  fn look_enlarges_what_was_drawn_too_small() {
    let mut small = plain(BLACK, 10, 10);
    small.pixels[..50].fill(RED);
    let large = small.enlarged(20, 20).unwrap();
    assert_eq!((large.width, large.height), (20, 20));
    assert_eq!([large.pixels[25], large.pixels[375]], [RED, BLACK]);
  }

  #[test]
  fn look_does_not_take_a_blinking_line_for_a_change() {
    let empty = plain(WHITE, 400, 300);
    let with = |place: Area| {
      let mut shot = empty.clone();
      for row in place.y..place.y + place.height {
        let start = row as usize * shot.width + place.x as usize;
        shot.pixels[start..start + place.width as usize].fill(BLACK);
      }
      scene(shot).tiles()
    };
    let before = scene(empty.clone()).tiles();
    assert!(!before.differ(&before));
    assert!(!before.differ(&with(area(103, 50, 2, 40))));
    assert!(before.differ(&with(area(100, 50, 12, 12))));
    assert!(before.differ(&with(area(103, 0, 2, 300))));
    let far = with(area(300, 200, 50, 50));
    let near = |other: &Tiles, x: i32, y: i32| before.compare(other, area(x - 24, y - 24, 48, 48));
    let (same, may_blink, other) = (Compared::Same, Compared::MayBlink, Compared::Other);
    assert!(near(&far, 310, 210) == other && near(&far, 290, 195) == other);
    assert!(near(&far, 100, 100) == same && near(&far, 0, 0) == same);
    let line = with(area(103, 50, 2, 40));
    assert!(near(&line, 100, 60) == may_blink && near(&line, 300, 60) == same);
    assert_eq!(near(&scene(plain(WHITE, 200, 100)).tiles(), 195, 95), other);
  }

  #[test]
  fn look_finds_the_place_of_a_point_in_a_smaller_picture() {
    let window = area(100, 100, 400, 300);
    let shots = [
      (window, plain(RED, 400, 300)),
      (area(0, 100, 100, 100), plain(RED, 100, 100)),
    ];
    let tiles = put_together(window, &shots).tiles();
    let place = |x, y| {
      tiles
        .place_in_the_window(Point { x, y }, (250, 150))
        .map(|place| (place.x, place.y))
    };
    assert_eq!(place(50, 0), Some((1, 1)));
    assert_eq!(place(249, 149), Some((399, 299)));
    assert_eq!(place(0, 0), Some((-99, 1)));
    assert_eq!([place(250, 0), place(0, 150), place(-1, 0)], [None; 3]);
  }
}
