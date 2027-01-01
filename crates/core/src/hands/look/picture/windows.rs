use std::collections::HashMap;
use std::ffi::c_void;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use std::sync::mpsc::{self, TryRecvError};
use std::time::{Duration, Instant};

use image::RgbaImage;
use image::imageops::{self, FilterType};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
  Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureAccess, GraphicsCaptureAccessKind,
  GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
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

use super::{NoPicture, PRINT, Shot, Stands, Tiles, WHITE, put_together};
use crate::hands::look::tree::{common, from};
use crate::hands::look::whose::{drawn_scale, is_all_on_the_screen, is_on_the_usual_desktop};
use crate::hands::patience::{Free, within};
use crate::hands::window::{exists, place_in_sight, place_with_edges};
use crate::hands::{Area, Handle, Point, Stop, Trouble};

const FRAME: Duration = Duration::from_secs(1);

const CAPTURE: Duration = Duration::from_secs(3);

/// Or each picture would wait as long for what does not come.
const REST: Duration = Duration::from_secs(60);

/// What moves by itself is never the same twice.
const MOST_AGAIN: usize = 3;

#[derive(Default)]
pub struct Source {
  gpu: Option<Rc<Gpu>>,
  has_asked: bool,
  rests_until: Option<Instant>,
  /// The [sign](Shot::sign) of the last one, for a window that is at rest need not be printed again.
  pub(super) printed: HashMap<Handle, u64>,
  /// What a test makes of each printed picture, row after row of so many pixels.
  #[cfg(test)]
  pub(super) spoils: Option<Spoils>,
}

#[cfg(test)]
pub type Spoils = Box<dyn FnMut(&mut [u32], usize)>;

pub struct Watching {
  gpu: Rc<Gpu>,
  capture: Capture,
  last: Rc<Tiles>,
}

struct Capture {
  window: Handle,
  item: GraphicsCaptureItem,
  size: SizeInt32,
  pool: Direct3D11CaptureFramePool,
  session: GraphicsCaptureSession,
  _handler: TypedEventHandler<Direct3D11CaptureFramePool, IInspectable>,
  arrived: mpsc::Receiver<()>,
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

  fn sign(&self) -> u64 {
    let mut sign = DefaultHasher::new();
    (self.width, self.height, &self.pixels).hash(&mut sign);
    sign.finish()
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
      unsure: Vec::new(),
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
      unsure: Vec::new(),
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

impl Drop for Capture {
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

impl Source {
  pub fn watch(&mut self, window: Handle, stop: &Stop) -> std::result::Result<Option<Watching>, Trouble> {
    let rests = self.rests_until.is_some_and(|until| Instant::now() < until);
    if rests || is_kept(window) || !is_on_the_usual_desktop() || !is_all_on_the_screen(window) {
      return Ok(None);
    }
    if self.gpu.is_none() {
      self.gpu = Gpu::new().ok().map(Rc::new);
    }
    let Some(gpu) = &self.gpu else { return Ok(None) };
    let Ok(capture) = gpu.open(window) else { return Ok(None) };
    let first = first_frame(&capture.arrived, stop, || capture.tiles(gpu))?;
    Ok(first.map(|last| Watching {
      gpu: gpu.clone(),
      capture,
      last,
    }))
  }

  pub fn shoot(&mut self, window: Handle, stands: Stands, stop: &Stop) -> std::result::Result<Shot, NoPicture> {
    if is_kept(window) {
      return Err(NoPicture::Kept);
    }
    let inner = inner(window);
    self.printed.retain(|window, _| exists(*window));
    let last = self.printed.get(&window).copied();
    let mut sign = last;
    #[cfg(test)]
    let mut spoils = self.spoils.take();
    let mut frame = || self.frame(window, stop);
    let mut print = || {
      let ends = Instant::now() + PRINT;
      let take = || {
        let left = ends.saturating_duration_since(Instant::now());
        let shot = (!left.is_zero()).then(|| print(window, left, stop)).flatten()?;
        #[cfg(test)]
        let shot = spoiled(shot, &mut spoils);
        Some(shot)
      };
      let shot = match stands {
        Stands::Alone => same_twice(last, take),
        Stands::InARow => unproven(take),
      }?;
      sign = Some(shot.sign());
      Some(shot)
    };
    // Windows lets nothing be drawn beyond the edge of the screen, unless it asks for it as `PrintWindow` does.
    let ways: [&mut dyn FnMut() -> Option<Shot>; 2] = match is_all_on_the_screen(window) {
      true => [&mut frame, &mut print],
      false => [&mut print, &mut frame],
    };
    let shot = first_with_something(ways, inner).ok_or(NoPicture::Failed);
    self.printed.extend(sign.map(|sign| (window, sign)));
    #[cfg(test)]
    {
      self.spoils = spoils;
    }
    shot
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

  fn open(&self, window: Handle) -> Result<Capture> {
    let makes: IGraphicsCaptureItemInterop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    // SAFETY: a window that is gone is an error like any other.
    let item: GraphicsCaptureItem = unsafe { makes.CreateForWindow(window.into()) }?;
    let format = DirectXPixelFormat::B8G8R8A8UIntNormalized;
    let size = item.Size()?;
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&self.shared, format, 1, size)?;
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
    let capture = Capture {
      window,
      item,
      size,
      pool,
      session,
      _handler: handler,
      arrived,
    };
    capture.session.StartCapture()?;
    Ok(capture)
  }

  fn frame(&self, window: Handle) -> Result<Shot> {
    let capture = self.open(window)?;
    capture.arrived.recv_timeout(FRAME).map_err(|_| Error::from(E_FAIL))?;
    self.read(&capture.pool.TryGetNextFrame()?)
  }

  fn read(&self, frame: &Direct3D11CaptureFrame) -> Result<Shot> {
    let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
    let size = frame.ContentSize()?;
    // SAFETY: the rows are read while they are mapped, and only as far as they go.
    unsafe {
      let drawn: ID3D11Texture2D = access.GetInterface()?;
      let mut about = D3D11_TEXTURE2D_DESC::default();
      drawn.GetDesc(&mut about);
      let (width, height) = frame_dimensions(size, &about)?;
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
      let mut pixels = Vec::with_capacity(width * height);
      for row in 0..height {
        let start = mapped.pData.cast::<u8>().add(row * mapped.RowPitch as usize);
        pixels.extend_from_slice(std::slice::from_raw_parts(start.cast::<u32>(), width));
      }
      self.context.Unmap(&to, 0);
      Ok(Shot {
        pixels,
        unsure: Vec::new(),
        width,
        height,
      })
    }
  }
}

fn frame_dimensions(size: SizeInt32, texture: &D3D11_TEXTURE2D_DESC) -> Result<(usize, usize)> {
  if size.Width <= 0 || size.Height <= 0 || size.Width as u32 > texture.Width || size.Height as u32 > texture.Height {
    return Err(E_FAIL.into());
  }
  Ok((size.Width as usize, size.Height as usize))
}

fn first_frame<T>(
  arrived: &mpsc::Receiver<()>,
  stop: &Stop,
  mut read: impl FnMut() -> Option<T>,
) -> std::result::Result<Option<T>, Trouble> {
  let deadline = Instant::now() + FRAME;
  while Instant::now() < deadline {
    stop.check()?;
    match arrived.recv_timeout(Duration::from_millis(50)) {
      Ok(()) => {
        stop.check()?;
        if let Some(frame) = read() {
          return Ok(Some(frame));
        }
      }
      Err(mpsc::RecvTimeoutError::Timeout) => {}
      Err(mpsc::RecvTimeoutError::Disconnected) => break,
    }
  }
  Ok(None)
}

impl Capture {
  fn tiles(&self, gpu: &Gpu) -> Option<Rc<Tiles>> {
    let frame = self.pool.TryGetNextFrame().ok()?;
    let shot = gpu.read(&frame).ok()?;
    let at = place_in_sight(self.window);
    Some(Rc::new(put_together(at, &[(at, shot)]).tiles()))
  }
}

impl Watching {
  pub fn current(&mut self, stop: &Stop) -> std::result::Result<Option<Rc<Tiles>>, Trouble> {
    if self.capture.item.Size().ok() != Some(self.capture.size)
      || is_kept(self.capture.window)
      || !is_all_on_the_screen(self.capture.window)
    {
      return Ok(None);
    }
    let mut any = false;
    loop {
      stop.check()?;
      match self.capture.arrived.try_recv() {
        Ok(()) => any = true,
        Err(TryRecvError::Empty) => break,
        Err(TryRecvError::Disconnected) => return Ok(None),
      }
    }
    if any {
      let Some(next) = self.capture.tiles(&self.gpu) else {
        return Ok(None);
      };
      self.last = next;
    }
    Ok(Some(self.last.clone()))
  }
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

/// `PrintWindow` has the app draw its window anew, and now and then gives what is there before that is done. What was shown or
/// made larger a moment ago comes as black. It tells neither, so only what two pictures show alike is sure.
fn same_twice(last: Option<u64>, mut take: impl FnMut() -> Option<Shot>) -> Option<Shot> {
  let mut shot = take()?;
  if Some(shot.sign()) == last {
    return Some(shot);
  }
  let mut before = None;
  for _ in 0..MOST_AGAIN {
    let Some(next) = take() else { break };
    if next == shot {
      return Some(next);
    }
    before = Some(std::mem::replace(&mut shot, next));
  }
  let before = before.filter(|before| (before.width, before.height) == (shot.width, shot.height));
  shot.unsure = match before {
    Some(before) => before
      .pixels
      .iter()
      .zip(&shot.pixels)
      .map(|(one, other)| one != other)
      .collect(),
    None => vec![true; shot.pixels.len()],
  };
  Some(shot)
}

fn unproven(take: impl FnOnce() -> Option<Shot>) -> Option<Shot> {
  let shot = take()?;
  Some(Shot {
    unsure: vec![true; shot.pixels.len()],
    ..shot
  })
}

#[cfg(test)]
fn spoiled(mut shot: Shot, spoils: &mut Option<Spoils>) -> Shot {
  if let Some(spoils) = spoils {
    spoils(&mut shot.pixels, shot.width);
  }
  shot
}

/// The app itself is asked to draw, so it can take as long as the app wants.
fn print(window: Handle, limit: Duration, stop: &Stop) -> Option<Shot> {
  let (whole, seen) = (place_with_edges(window), place_in_sight(window));
  let scale = drawn_scale(window);
  let side = |side: i32| (side as f32 * scale).round() as i32;
  let (width, height) = (side(whole.width), side(whole.height));
  let shot = within(limit, stop, move || printed(window.into(), width, height))??;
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
    pixels.map(|pixels| Shot {
      pixels,
      unsure: Vec::new(),
      width,
      height,
    })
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

  use super::super::tests::{BLACK, RED, area, plain, scene};
  use super::*;

  #[test]
  fn look_rejects_a_frame_clipped_by_the_old_pool_when_the_window_grows() {
    let old = D3D11_TEXTURE2D_DESC {
      Width: 300,
      Height: 200,
      ..Default::default()
    };
    let wider = SizeInt32 {
      Width: 500,
      Height: 200,
    };
    assert!(frame_dimensions(wider, &old).is_err());
    assert!(
      frame_dimensions(
        SizeInt32 {
          Width: 300,
          Height: 201
        },
        &old
      )
      .is_err()
    );
    let new = D3D11_TEXTURE2D_DESC { Width: 500, ..old };
    assert_eq!(frame_dimensions(wider, &new).unwrap(), (500, 200));
    let before = plain(RED, 500, 200);
    let mut after = before.clone();
    after.pixels[300..500].fill(BLACK);
    assert!(scene(before).tiles().differ(&scene(after).tiles()));
  }

  #[test]
  fn look_reads_a_single_frame_that_arrives_during_the_wait() {
    let (send, arrived) = mpsc::sync_channel(0);
    let sender = std::thread::spawn(move || send.send(()));
    let frame = first_frame(&arrived, &Stop::never(), || Some(42)).unwrap();
    sender.join().unwrap().unwrap();
    assert_eq!(frame, Some(42));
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

  /// On a busy computer it takes longer than the camera waits.
  fn frame_in_time(window: HWND) -> Option<Shot> {
    let began = Instant::now();
    loop {
      match Source::default().frame(window.into(), &Stop::never()) {
        None if began.elapsed() < Duration::from_secs(60) => {}
        shot => return shot,
      }
    }
  }

  #[test]
  fn look_does_not_take_an_old_picture_of_a_covered_window() {
    // SAFETY: it lasts as long as the program.
    unsafe { CoIncrementMTAUsage() }.unwrap();
    let below = hidden_window();
    let over = hidden_window_of(0xffff_0000 | 0x0000_00ff);
    let shot = frame_in_time(below).unwrap();
    let middle = shot.pixels[shot.pixels.len() / 2];
    assert_eq!(middle, RED);
    repaint_hidden(below, 0xff00_ff00);
    let shot = frame_in_time(below).unwrap();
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
    let shot = frame_in_time(window);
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
  fn look_is_sure_only_of_what_two_pictures_show_alike() {
    let whole = plain(RED, 8, 8);
    let mut half = whole.clone();
    half.pixels[32..].fill(BLACK);
    let taken = |last: Option<&Shot>, shots: &[&Shot]| {
      let mut left = shots.iter().map(|shot| (*shot).clone());
      let shot = same_twice(last.map(Shot::sign), || left.next()).unwrap();
      (shot, left.count())
    };
    assert_eq!(taken(Some(&whole), &[&whole, &half]), (whole.clone(), 1));
    assert_eq!(taken(None, &[&whole, &whole, &half]), (whole.clone(), 1));
    assert_eq!(taken(Some(&whole), &[&half, &whole, &whole, &half]), (whole.clone(), 1));
    let unsure = |shot: &Shot, from: usize| Shot {
      unsure: (0..64).map(|at| at >= from).collect(),
      ..shot.clone()
    };
    assert_eq!(
      taken(None, &[&whole, &half, &whole, &half, &half]),
      (unsure(&half, 32), 1)
    );
    assert_eq!(taken(None, &[&half]), (unsure(&half, 0), 0));
    assert_eq!(taken(None, &[&plain(RED, 4, 4), &half]), (unsure(&half, 0), 0));
  }

  #[test]
  fn look_sees_a_button_change_beside_what_never_rests() {
    let frame = |button: u32, moved: usize| {
      let mut shot = plain(WHITE, 200, 200);
      shot.pixels[moved * 16 * 200..][..16 * 200].fill(BLACK);
      for row in shot.pixels.chunks_exact_mut(200).skip(160).take(32) {
        row[40..120].fill(button);
      }
      shot
    };
    let (grey, blue, green) = (0xff80_8080, 0xff00_00ff, 0xff00_ff00);
    let mut settles = [grey, blue, blue, blue].into_iter().zip(0..);
    let before = same_twice(None, || settles.next().map(|(button, moved)| frame(button, moved)));
    let before = scene(before.unwrap()).tiles();
    let after = |button| {
      let [last, now] = [4, 5].map(|moved| scene(unproven(|| Some(frame(button, moved))).unwrap()).tiles());
      now.confirmed_by(&last)
    };
    assert!(before.surely_differ(&after(green)));
    assert!(!before.surely_differ(&after(blue)));
  }

  #[test]
  fn look_enlarges_what_was_drawn_too_small() {
    let mut small = plain(BLACK, 10, 10);
    small.pixels[..50].fill(RED);
    let large = small.enlarged(20, 20).unwrap();
    assert_eq!((large.width, large.height), (20, 20));
    assert_eq!([large.pixels[25], large.pixels[375]], [RED, BLACK]);
  }
}
