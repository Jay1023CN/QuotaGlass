//! A native keyboard-accessible popup whose rows are painted by QuotaGlass.
//! The Win32 menu owns navigation, Escape, dismissal and monitor-edge fitting;
//! our theme never depends on the system's white menu preference.
use crate::system;
use std::ptr::null;
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT,MEASUREITEMSTRUCT,ODT_MENU,ODS_SELECTED};

const BASE:u32 = color(15,21,33);
const SELECT:u32 = color(38,54,80);
const TEXT:u32 = color(242,246,253);
const MUTED:u32 = color(139,151,171);
const ACCENT:u32 = color(164,201,241);
const RULE:u32 = color(42,52,71);
const fn color(r:u8,g:u8,b:u8)->u32 { r as u32 | (g as u32)<<8 | (b as u32)<<16 }

struct Item {
    text: Vec<u16>, shortcut: Vec<u16>,
    checked: bool, enabled: bool, line: bool,
    scale: f64,
}
impl Item {
    fn px(&self,n:f64)->i32 { (n*self.scale).round() as i32 }
}

pub struct Menu {
    handle: HMENU,
    brush: HBRUSH,
    items: Vec<Box<Item>>,
    scale:f64,
}
impl Menu {
    pub fn new(at:POINT)->Self {
        let scale=system::screen_at(at).scale;
        unsafe {
            let handle=CreatePopupMenu();
            let brush=CreateSolidBrush(BASE);
            let info=MENUINFO { cbSize:std::mem::size_of::<MENUINFO>() as u32, fMask:MIM_BACKGROUND, hbrBack:brush, ..Default::default() };
            SetMenuInfo(handle,&info);
            Self {handle,brush,items:Vec::new(),scale}
        }
    }
    pub fn add(&mut self,id:usize,text:&str,on:bool,enabled:bool) {
        let (label,shortcut)=text.split_once('\t').unwrap_or((text,""));
        let item=Box::new(Item {text:label.encode_utf16().collect(),shortcut:shortcut.encode_utf16().collect(),
            checked:on,enabled,line:false,scale:self.scale});
        self.insert(id,item,text);
    }
    pub fn line(&mut self) {
        self.insert(0,Box::new(Item{text:Vec::new(),shortcut:Vec::new(),checked:false,enabled:false,line:true,scale:self.scale}),"");
    }
    fn insert(&mut self,id:usize,item:Box<Item>,label:&str) {
        let state=if item.enabled {0} else {MFS_DISABLED} | if item.checked {MFS_CHECKED} else {0};
        let mut name=system::wide(label);
        let info=MENUITEMINFOW {
            cbSize:std::mem::size_of::<MENUITEMINFOW>() as u32,
            fMask:MIIM_FTYPE|MIIM_STATE|MIIM_ID|MIIM_DATA|MIIM_STRING,
            fType:MFT_OWNERDRAW | if item.line {MFT_SEPARATOR} else {0},
            fState:state, wID:id as u32,
            dwItemData:(&*item as *const Item) as usize,
            dwTypeData:name.as_mut_ptr(), cch:name.len().saturating_sub(1) as u32,
            ..Default::default()
        };
        unsafe {InsertMenuItemW(self.handle,self.items.len() as u32,1,&info);}
        self.items.push(item);
    }
    pub fn show(&self,owner:HWND,at:POINT)->u32 {
        unsafe {
            SetForegroundWindow(owner);
            // The native popup positions itself in the monitor work area and handles
            // mouse, keyboard, dismissal, high-DPI hit testing and selection.
            TrackPopupMenu(self.handle,TPM_RETURNCMD|TPM_RIGHTBUTTON|TPM_WORKAREA,at.x,at.y,0,owner,null()) as u32
        }
    }
}
impl Drop for Menu {
    fn drop(&mut self) {
        unsafe {DestroyMenu(self.handle);DeleteObject(self.brush);}
    }
}

pub unsafe fn measure(lparam: LPARAM) -> bool {
    if lparam==0 {return false;}
    let m=&mut *(lparam as *mut MEASUREITEMSTRUCT);
    if m.CtlType!=ODT_MENU || m.itemData==0 {return false;}
    let item=&*(m.itemData as *const Item);
    m.itemWidth=item.px(252.0) as u32;
    m.itemHeight=item.px(if item.line {10.0} else {30.0}) as u32;
    true
}

unsafe fn fill(dc:HDC,rect:&RECT,paint:u32) {
    let brush=CreateSolidBrush(paint);
    FillRect(dc,rect,brush);
    DeleteObject(brush);
}
pub unsafe fn draw(lparam: LPARAM) -> bool {
    if lparam==0 {return false;}
    let d=&*(lparam as *const DRAWITEMSTRUCT);
    if d.CtlType!=ODT_MENU || d.itemData==0 {return false;}
    let item=&*(d.itemData as *const Item);
    let rect=d.rcItem;
    let selected=item.enabled && d.itemState & ODS_SELECTED != 0;
    fill(d.hDC,&rect,BASE);
    if item.line {
        let y=(rect.top+rect.bottom)/2;
        fill(d.hDC,&RECT{left:rect.left+item.px(14.0),right:rect.right-item.px(14.0),top:y,bottom:y+1},RULE);
        return true;
    }
    if selected {
        fill(d.hDC,&RECT{left:rect.left+item.px(3.0),right:rect.right-item.px(3.0),top:rect.top+1,bottom:rect.bottom-1},SELECT);
    }
    let font=CreateFontW(-item.px(13.0),0,0,0,400,0,0,0,DEFAULT_CHARSET as u32,OUT_TT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,ANTIALIASED_QUALITY as u32,0,system::wide("Microsoft YaHei UI").as_ptr());
    if font.is_null(){return true;}
    let old=SelectObject(d.hDC,font);
    SetBkMode(d.hDC,TRANSPARENT as i32);
    let write=|text:&[u16],x:i32,right:bool,paint:u32| {
        if text.is_empty(){return;}
        let mut size=SIZE::default();
        GetTextExtentPoint32W(d.hDC,text.as_ptr(),text.len() as i32,&mut size);
        SetTextColor(d.hDC,paint);
        TextOutW(d.hDC,if right {x-size.cx}else{x},rect.top+(rect.bottom-rect.top-size.cy)/2,text.as_ptr(),text.len() as i32);
    };
    if item.checked {
        write(&[0x2713],rect.left+item.px(13.0),false,ACCENT);
    }
    write(&item.text,rect.left+item.px(35.0),false,if item.enabled {TEXT}else{MUTED});
    write(&item.shortcut,rect.right-item.px(12.0),true,MUTED);
    SelectObject(d.hDC,old);DeleteObject(font);
    true
}

#[cfg(test)]
#[test]
fn menu_palette_is_dark_and_text_bright() {
    assert!(BASE & 0xff < 32);
    assert!(TEXT & 0xff > 235);
    let item=Item{text:Vec::new(),shortcut:Vec::new(),checked:false,enabled:true,line:false,scale:1.25};
    assert_eq!(item.px(252.0),315);
}
