//! A picture of one window with how much each of its pixels covers, and from such pictures one of the whole monitor, on which
//! nobody has seen anything.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;
use std::{env, fs};

use simpleharness::on_screen::place::Area;
use simpleharness_ui::screen::png;
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::{E_FAIL, HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
use windows::Win32::Graphics::Direct3D11::{
  D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION,
  D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::{
  BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject,
  GetDC, GetDIBits, ReleaseDC, SelectObject,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::PW_RENDERFULLCONTENT;
use windows::core::{Interface, Result, factory};

use super::windows::place;

const FRAME: Duration = Duration::from_secs(10);

pub struct Shot {
  pub size: (i32, i32),
  /// Blue, green, red and how much they cover, by which the colours are multiplied already.
  pixels: Vec<[u8; 4]>,
}

impl Shot {
  pub fn of(window: i64) -> Self {
    taken(window).expect("Windows gives a picture of the window")
  }

  /// As an agent gets one of an app that draws in the old way. Windows has nothing of a window that stands far beside every
  /// monitor.
  pub fn printed(window: i64) -> Self {
    printed(window)
  }

  pub fn is_all(&self, [red, green, blue]: [u8; 3]) -> bool {
    self.pixels.iter().all(|pixel| pixel[..3] == [blue, green, red])
  }

  pub fn at(&self, x: i32, y: i32) -> [u8; 4] {
    self.pixels[(y * self.size.0 + x) as usize]
  }

  pub fn covers(&self, x: i32, y: i32) -> u8 {
    self.at(x, y)[3]
  }
}

/// From the front one on. A window of the test has nothing but its colour.
pub fn monitor(whole: Area, ground: [u8; 3], windows: &[(i64, Option<[u8; 3]>)]) -> Shot {
  let size = whole.size();
  let mut all = Shot {
    size,
    pixels: vec![[ground[2], ground[1], ground[0], 255]; (size.0 * size.1) as usize],
  };
  for (window, colour) in windows.iter().rev() {
    let stands = place(*window).unwrap();
    let shot = match colour {
      None => Shot::of(*window),
      Some([red, green, blue]) => Shot {
        size: stands.size(),
        pixels: vec![[*blue, *green, *red, 255]; (stands.width() * stands.height()) as usize],
      },
    };
    for y in 0..shot.size.1 {
      for x in 0..shot.size.0 {
        let (left, top) = (stands.left - whole.left + x, stands.top - whole.top + y);
        if !(0..size.0).contains(&left) || !(0..size.1).contains(&top) {
          continue;
        }
        let new = shot.at(x, y);
        let below = &mut all.pixels[(top * size.0 + left) as usize];
        for (below, new_part) in below.iter_mut().zip(new) {
          let kept = u32::from(*below) * (255 - u32::from(new[3])) / 255;
          *below = (kept + u32::from(new_part)).min(255) as u8;
        }
      }
    }
  }
  all
}

/// For `dev.py picture`.
pub fn keep(shot: &Shot, name: &str) {
  let Some(folder) = env::var_os("SIMPLEHARNESS_PICTURES").map(PathBuf::from) else {
    return;
  };
  fs::create_dir_all(&folder).unwrap();
  let colours = shot
    .pixels
    .iter()
    .flat_map(|[blue, green, red, _]| [*red, *green, *blue, 255]);
  let (width, height) = shot.size;
  let picture = png(width as u32, height as u32, colours.collect());
  fs::write(folder.join(format!("{name}.png")), picture).unwrap();
}

fn printed(window: i64) -> Shot {
  let size = place(window).expect("the window is there").size();
  let mut pixels = vec![[0_u8; 4]; (size.0 * size.1) as usize];
  let mut about = BITMAPINFO {
    bmiHeader: BITMAPINFOHEADER {
      biSize: size_of::<BITMAPINFOHEADER>() as u32,
      biWidth: size.0,
      // Below zero, so that the first row is the upper one.
      biHeight: -size.1,
      biPlanes: 1,
      biBitCount: 32,
      ..Default::default()
    },
    ..Default::default()
  };
  // SAFETY: the pixels have the room that `about` says, and all that is made here is deleted.
  unsafe {
    let screen = GetDC(None);
    let (on, bitmap) = (
      CreateCompatibleDC(Some(screen)),
      CreateCompatibleBitmap(screen, size.0, size.1),
    );
    let before = SelectObject(on, bitmap.into());
    let is_printed = PrintWindow(HWND(window as isize as _), on, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT));
    SelectObject(on, before);
    let into = pixels.as_mut_ptr().cast();
    GetDIBits(on, bitmap, 0, size.1 as u32, Some(into), &mut about, DIB_RGB_COLORS);
    let _ = DeleteObject(bitmap.into());
    let _ = DeleteDC(on);
    ReleaseDC(None, screen);
    assert!(is_printed.as_bool(), "Windows gives a picture of it");
  }
  Shot { size, pixels }
}

struct Device {
  device: ID3D11Device,
  context: ID3D11DeviceContext,
}

fn taken(window: i64) -> Result<Shot> {
  let (mut device, mut context) = (None, None);
  let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
  // SAFETY: only calls of COM, and what they write outlives them. A window that is gone is an error like any other.
  let (item, shared): (GraphicsCaptureItem, IDirect3DDevice) = unsafe {
    D3D11CreateDevice(
      None,
      D3D_DRIVER_TYPE_WARP,
      HMODULE::default(),
      flags,
      None,
      D3D11_SDK_VERSION,
      Some(&mut device),
      None,
      Some(&mut context),
    )?;
    let own: IDXGIDevice = device.as_ref().unwrap().cast()?;
    let makes: IGraphicsCaptureItemInterop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    (
      makes.CreateForWindow(HWND(window as isize as _))?,
      CreateDirect3D11DeviceFromDXGIDevice(&own)?.cast()?,
    )
  };
  let device = Device {
    device: device.unwrap(),
    context: context.unwrap(),
  };
  let format = DirectXPixelFormat::B8G8R8A8UIntNormalized;
  let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&shared, format, 1, item.Size()?)?;
  let session = pool.CreateCaptureSession(&item)?;
  let _ = session.SetIsBorderRequired(false);
  let _ = session.SetIsCursorCaptureEnabled(false);
  let (tell, arrived) = mpsc::channel();
  pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
    let _ = tell.send(());
    Ok(())
  }))?;
  session.StartCapture()?;
  arrived.recv_timeout(FRAME).expect("Windows takes the picture in time");
  let shot = device.read(&pool.TryGetNextFrame()?);
  session.Close()?;
  pool.Close()?;
  shot
}

impl Device {
  fn read(&self, frame: &Direct3D11CaptureFrame) -> Result<Shot> {
    let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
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
      let to = to.ok_or(E_FAIL)?;
      self.context.CopyResource(&to, &drawn);
      let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
      self.context.Map(&to, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
      let mut pixels = Vec::new();
      for row in 0..about.Height as usize {
        let start = mapped.pData.cast::<u8>().add(row * mapped.RowPitch as usize);
        pixels.extend_from_slice(std::slice::from_raw_parts(
          start.cast::<[u8; 4]>(),
          about.Width as usize,
        ));
      }
      self.context.Unmap(&to, 0);
      Ok(Shot {
        size: (about.Width as i32, about.Height as i32),
        pixels,
      })
    }
  }
}
