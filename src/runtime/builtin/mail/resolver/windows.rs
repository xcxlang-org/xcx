use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6};
use std::path::PathBuf;
use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, NO_ERROR};
use windows_sys::Win32::NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp};
use windows_sys::Win32::Networking::WinSock::{AF_UNSPEC, AF_INET, AF_INET6, SOCKADDR, SOCKADDR_IN, SOCKADDR_IN6};
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use super::super::{ResolutionError, ResolverSettings};
use super::super::settings::{CONFIG_LIMIT, SERVER_LIMIT, SEARCH_LIMIT, read_config};

#[cfg(test)]
#[path = "../../../../../tests/mail_m3b/windows_dns_configuration.rs"]
mod windows_dns_configuration;

const ADAPTER_BYTES: usize = 256 * 1024;

struct Adapters(Vec<u64>);

impl Adapters {
    fn read<T: Copy>(&self, pointer: *const T) -> Result<T, ResolutionError> {
        let begin = self.0.as_ptr() as usize;
        let position = pointer as usize;
        if position < begin || position.checked_add(std::mem::size_of::<T>()).is_none_or(|end| end > begin + ADAPTER_BYTES) {
            return Err(ResolutionError::Configuration);
        }
        Ok(unsafe { pointer.read_unaligned() })
    }

    fn suffix(&self, pointer: *const u16) -> Result<Option<String>, ResolutionError> {
        if pointer.is_null() { return Ok(None); }
        let mut units = [0; 254];
        for (index, slot) in units.iter_mut().enumerate() {
            *slot = self.read(pointer.wrapping_add(index))?;
            if *slot == 0 {
                return if index == 0 { Ok(None) } else {
                    String::from_utf16(&units[..index]).map(Some).map_err(|_| ResolutionError::Configuration)
                };
            }
        }
        Err(ResolutionError::Capacity)
    }

    fn address(&self, pointer: *const SOCKADDR, length: i32) -> Result<SocketAddr, ResolutionError> {
        let header = self.read(pointer)?;
        match header.sa_family {
            AF_INET if length >= std::mem::size_of::<SOCKADDR_IN>() as i32 => {
                let address = self.read(pointer.cast::<SOCKADDR_IN>())?;
                let ip = Ipv4Addr::from(unsafe { address.sin_addr.S_un.S_addr }.to_ne_bytes());
                Ok(SocketAddr::from((ip, 53)))
            }
            AF_INET6 if length >= std::mem::size_of::<SOCKADDR_IN6>() as i32 => {
                let address = self.read(pointer.cast::<SOCKADDR_IN6>())?;
                let ip = Ipv6Addr::from(unsafe { address.sin6_addr.u.Byte });
                let scope = unsafe { address.Anonymous.sin6_scope_id };
                Ok(SocketAddrV6::new(ip, 53, address.sin6_flowinfo, scope).into())
            }
            _ => Err(ResolutionError::Configuration),
        }
    }
}

fn search_list() -> Result<Option<String>, ResolutionError> {
    let key: Vec<u16> = "SYSTEM\\CurrentControlSet\\Services\\Tcpip\\Parameters\0".encode_utf16().collect();
    let value: Vec<u16> = "SearchList\0".encode_utf16().collect();
    let mut bytes = vec![0u16; CONFIG_LIMIT / 2];
    let mut size = CONFIG_LIMIT as u32;
    let status = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ,
        std::ptr::null_mut(), bytes.as_mut_ptr().cast(), &mut size) };
    if status == ERROR_FILE_NOT_FOUND { return Ok(None); }
    if status == ERROR_MORE_DATA || size as usize > CONFIG_LIMIT { return Err(ResolutionError::Capacity); }
    if status != NO_ERROR || size % 2 != 0 { return Err(ResolutionError::Configuration); }
    let size = size as usize / 2;
    let end = bytes[..size].iter().position(|unit| *unit == 0).ok_or(ResolutionError::Configuration)?;
    let value = String::from_utf16(&bytes[..end]).map_err(|_| ResolutionError::Configuration)?;
    Ok((!value.trim().is_empty()).then_some(value))
}

pub(crate) fn load() -> Result<ResolverSettings, ResolutionError> {
    let mut buffer = Adapters(vec![0; ADAPTER_BYTES / 8]);
    let mut size = ADAPTER_BYTES as u32;
    let flags = GAA_FLAG_SKIP_UNICAST | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_FRIENDLY_NAME;
    let status = unsafe { GetAdaptersAddresses(AF_UNSPEC as u32, flags, std::ptr::null(), buffer.0.as_mut_ptr().cast(), &mut size) };
    if status == ERROR_BUFFER_OVERFLOW || size as usize > ADAPTER_BYTES { return Err(ResolutionError::Capacity); }
    if status != NO_ERROR { return Err(ResolutionError::Configuration); }
    let mut servers = Vec::new();
    let mut search = Vec::new();
    let mut pointer = buffer.0.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
    let mut adapters = 0;
    while !pointer.is_null() {
        adapters += 1;
        if adapters > 256 { return Err(ResolutionError::Capacity); }
        let adapter = buffer.read(pointer)?;
        if adapter.OperStatus == IfOperStatusUp {
            if let Some(suffix) = buffer.suffix(adapter.DnsSuffix)? {
                if !search.contains(&suffix) {
                    if search.len() == SEARCH_LIMIT { return Err(ResolutionError::Capacity); }
                    search.push(suffix);
                }
            }
            let mut dns = adapter.FirstDnsServerAddress;
            let mut count = 0;
            while !dns.is_null() {
                count += 1;
                if count > SERVER_LIMIT { return Err(ResolutionError::Capacity); }
                let entry = buffer.read(dns)?;
                let server = buffer.address(entry.Address.lpSockaddr, entry.Address.iSockaddrLength)?;
                if !servers.contains(&server) {
                    if servers.len() == SERVER_LIMIT { return Err(ResolutionError::Capacity); }
                    servers.push(server);
                }
                dns = entry.Next;
            }
        }
        pointer = adapter.Next;
    }
    if let Some(list) = search_list()? {
        search.clear();
        for domain in list.split(',').map(str::trim).filter(|domain| !domain.is_empty()) {
            if search.len() == SEARCH_LIMIT { return Err(ResolutionError::Capacity); }
            search.push(domain.to_owned());
        }
    }
    let mut path = [0u16; 512];
    let length = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), path.len() as u32) } as usize;
    if length == 0 { return Err(ResolutionError::Configuration); }
    if length >= path.len() { return Err(ResolutionError::Capacity); }
    use std::os::windows::ffi::OsStringExt;
    let path = PathBuf::from(std::ffi::OsString::from_wide(&path[..length])).join("drivers/etc/hosts");
    let hosts = read_config(&path, true)?;
    let search: Vec<_> = search.iter().map(String::as_str).collect();
    ResolverSettings::new(&servers, &search, &hosts, 1)
}
