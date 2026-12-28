//! Windows' own Bluetooth.
use super::{number_of, text_of, Confirm, CHANNEL, COMPANY};
use crate::service::log;
use std::ffi::c_void;
use std::io;
use std::mem::size_of;
use std::net::TcpStream;
use std::os::windows::io::FromRawSocket;
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use std::thread;
use std::time::Duration;
use windows::core::{Ref, BOOL, GUID};
use windows::Devices::Bluetooth::Advertisement::{BluetoothLEAdvertisementReceivedEventArgs, BluetoothLEAdvertisementWatcher, BluetoothLEScanningMode, BluetoothLEAdvertisementPublisher, BluetoothLEAdvertisementPublisherStatus, BluetoothLEManufacturerData};
use windows::Devices::Bluetooth::BluetoothAdapter;
use windows::Devices::Radios::RadioState;
use windows::Foundation::TypedEventHandler;
use windows::Storage::Streams::{DataReader, DataWriter};
use windows::Win32::Devices::Bluetooth::*;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Networking::WinSock::{accept, bind, closesocket, connect, listen as wait_for, setsockopt, socket, WSAGetLastError, INVALID_SOCKET, SOCKADDR, SOCKET, SOCK_STREAM};

/// Answers the system when a device wants to pair: the number, and whether the person says that it is the same.
static CONFIRM: Mutex<Option<Confirm>> = Mutex::new(None);

type Result<T> = std::result::Result<T, String>;

fn said(error: windows::core::Error) -> String {
    error.message()
}

fn failed() -> io::Error {
    io::Error::from_raw_os_error(unsafe { WSAGetLastError() }.0)
}


/// This computer's address and whether its Bluetooth is on; None without Bluetooth.
pub fn radio() -> Result<(String, bool)> {
    let look = || -> windows::core::Result<(String, bool)> {
        let adapter = BluetoothAdapter::GetDefaultAsync()?.get()?;
        Ok((text_of(adapter.BluetoothAddress()?), adapter.GetRadioAsync()?.get()?.State()? == RadioState::On))
    };
    look().map_err(said)
}

/// The devices paired with the system.
pub fn system_paired() -> Vec<String> {
    let wanted = BLUETOOTH_DEVICE_SEARCH_PARAMS { dwSize: size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32, fReturnAuthenticated: true.into(), ..Default::default() };
    let mut info = BLUETOOTH_DEVICE_INFO { dwSize: size_of::<BLUETOOTH_DEVICE_INFO>() as u32, ..Default::default() };
    let mut all = vec![];
    unsafe {
        let Ok(search) = BluetoothFindFirstDevice(&wanted, &mut info) else { return all };
        loop {
            if info.fAuthenticated.as_bool() {
                all.push(text_of(info.Address.Anonymous.ullLong));
            }
            if BluetoothFindNextDevice(search, &mut info).is_err() {
                break;
            }
        }
        let _ = BluetoothFindDeviceClose(search);
    }
    all
}

fn new_socket() -> io::Result<SOCKET> {
    let sock = unsafe { socket(AF_BTH as i32, SOCK_STREAM, BTHPROTO_RFCOMM as i32) }.map_err(|_| failed())?;
    if sock == INVALID_SOCKET { Err(failed()) } else { Ok(sock) }
}

/// The same calls serve for any kind of socket, so from here on it is one like those of WiFi.
fn stream_of(sock: SOCKET) -> TcpStream {
    unsafe { TcpStream::from_raw_socket(sock.0 as _) }
}

const PLACE: i32 = size_of::<SOCKADDR_BTH>() as i32;

pub fn open(address: &str) -> io::Result<TcpStream> {
    let sock = new_socket()?;
    let place = SOCKADDR_BTH {
        addressFamily: AF_BTH, btAddr: number_of(address).ok_or(io::ErrorKind::InvalidInput)?, serviceClassId: GUID::zeroed(), port: CHANNEL as u32,
    };
    unsafe {
        let _ = setsockopt(sock, SOL_RFCOMM as i32, SO_BTH_ENCRYPT as i32, Some(&1u32.to_ne_bytes()));
        if connect(sock, &place as *const _ as *const SOCKADDR, PLACE) != 0 {
            let error = failed();
            closesocket(sock);
            return Err(error);
        }
    }
    Ok(stream_of(sock))
}

/// Takes connections until something fails. `ready` is called once it listens.
pub fn take(ready: impl Fn(), each: impl Fn(TcpStream, String)) -> io::Result<()> {
    let _ = std::net::UdpSocket::bind("127.0.0.1:0");       // makes Rust start Windows' sockets
    let door = new_socket()?;
    let place = SOCKADDR_BTH { addressFamily: AF_BTH, port: CHANNEL as u32, ..Default::default() };
    let result = unsafe {
        if bind(door, &place as *const _ as *const SOCKADDR, PLACE) != 0 || wait_for(door, 4) != 0 {
            Err(failed())
        } else {
            ready();
            loop {
                let (mut from, mut size) = (SOCKADDR_BTH::default(), PLACE);
                match accept(door, Some(&mut from as *mut _ as *mut SOCKADDR), Some(&mut size)) {
                    Ok(sock) if sock != INVALID_SOCKET => each(stream_of(sock), text_of({ from.btAddr } & 0xffff_ffff_ffff)),
                    _ => break Err(failed()),
                }
            }
        }
    };
    unsafe { closesocket(door) };
    result
}

unsafe extern "system" fn wants_to_pair(_: *const c_void, asked: *const BLUETOOTH_AUTHENTICATION_CALLBACK_PARAMS) -> BOOL {
    let asked = &*asked;
    let (address, method, number) = (asked.deviceInfo.Address, asked.authenticationMethod, asked.Anonymous.Numeric_Value);
    // The person takes a while, and Windows waits for this function.
    thread::spawn(move || {
        let confirm = CONFIRM.lock().unwrap().clone();
        // Without a number to compare it could be anybody.
        let accepted = method == BLUETOOTH_AUTHENTICATION_METHOD_NUMERIC_COMPARISON && confirm.is_some_and(|confirm| confirm(format!("{number:06}")));
        let answer = BLUETOOTH_AUTHENTICATE_RESPONSE {
            bthAddressRemote: address, authMethod: method, negativeResponse: !accepted as u8,
            Anonymous: BLUETOOTH_AUTHENTICATE_RESPONSE_0 { numericCompInfo: BLUETOOTH_NUMERIC_COMPARISON_INFO { NumericValue: number } },
        };
        let code = unsafe { BluetoothSendAuthenticationResponseEx(None, &answer) };
        log(format_args!("Bluetooth pairing: {} ({code})", if accepted { "accepted" } else { "turned down" }));
    });
    true.into()
}

/// While it exists, the pairings of this computer are asked to the person here.
pub struct Door {
    agent: isize,
}

pub fn open_door(confirm: Confirm) -> Result<Door> {
    *CONFIRM.lock().unwrap() = Some(confirm);
    let mut door = Door { agent: 0 };
    unsafe {
        if BluetoothRegisterForAuthenticationEx(None, &mut door.agent, Some(wants_to_pair), None) != 0 {
            door.agent = 0;
            log("Bluetooth: the system will ask by itself");
        }
    }
    Ok(door)
}

impl Drop for Door {
    fn drop(&mut self) {
        unsafe {
            if self.agent != 0 {
                let _ = BluetoothUnregisterAuthentication(self.agent);
            }
        }
        *CONFIRM.lock().unwrap() = None;
    }
}

/// Makes the two systems pair.
pub fn pair(address: &str) -> io::Result<()> {
    let mut info = BLUETOOTH_DEVICE_INFO { dwSize: size_of::<BLUETOOTH_DEVICE_INFO>() as u32, ..Default::default() };
    info.Address.Anonymous.ullLong = number_of(address).unwrap_or(0);
    match unsafe { BluetoothAuthenticateDeviceEx(None, None::<HANDLE>, &mut info, None, MITMProtectionRequiredGeneralBonding) } {
        0 => Ok(()),
        code => Err(io::Error::from_raw_os_error(code as i32)),
    }
}

/// Hears advertisements while it exists.
pub struct Watcher(BluetoothLEAdvertisementWatcher);

impl Drop for Watcher {
    fn drop(&mut self) {
        let _ = self.0.Stop();
    }
}

/// `says` gets the data of each advertisement with our company, and the address that sent it.
pub fn listen(says: Sender<(Vec<u8>, u64)>) -> Result<Watcher> {
    let start = || -> windows::core::Result<Watcher> {
        let watcher = BluetoothLEAdvertisementWatcher::new()?;
        watcher.SetScanningMode(BluetoothLEScanningMode::Active)?;
        watcher.Received(&TypedEventHandler::new(move |_, args: Ref<BluetoothLEAdvertisementReceivedEventArgs>| {
            if let Some(heard) = args.as_ref().and_then(|args| heard_from(args).ok().flatten()) {
                let _ = says.send(heard);
            }
            Ok(())
        }))?;
        watcher.Start()?;
        Ok(Watcher(watcher))
    };
    start().map_err(said)
}

fn heard_from(args: &BluetoothLEAdvertisementReceivedEventArgs) -> windows::core::Result<Option<(Vec<u8>, u64)>> {
    for part in args.Advertisement()?.ManufacturerData()? {
        if part.CompanyId()? == COMPANY {
            let buffer = part.Data()?;
            let mut data = vec![0; buffer.Length()? as usize];
            DataReader::FromBuffer(&buffer)?.ReadBytes(&mut data)?;
            return Ok(Some((data, args.BluetoothAddress()?)));
        }
    }
    Ok(None)
}

/// Advertises while it exists.
pub struct Beacon(BluetoothLEAdvertisementPublisher);

impl Drop for Beacon {
    fn drop(&mut self) {
        let _ = self.0.Stop();
    }
}

pub fn advertise(data: &[u8]) -> Result<Beacon> {
    publish(data).map(Beacon).map_err(said)
}

fn publish(data: &[u8]) -> windows::core::Result<BluetoothLEAdvertisementPublisher> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(data)?;
    let publisher = BluetoothLEAdvertisementPublisher::new()?;
    publisher.Advertisement()?.ManufacturerData()?.Append(&BluetoothLEManufacturerData::Create(COMPANY, &writer.DetachBuffer()?)?)?;
    publisher.Start()?;
    for _ in 0..20 {
        match publisher.Status()? {
            BluetoothLEAdvertisementPublisherStatus::Started => return Ok(publisher),
            BluetoothLEAdvertisementPublisherStatus::Aborted => break,
            _ => thread::sleep(Duration::from_millis(100)),
        }
    }
    Err(windows::core::Error::new(windows::Win32::Foundation::E_FAIL, "Windows did not start the advertisement"))
}
