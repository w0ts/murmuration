//! Names from tinkerglass's contract (device/sdk/tg_contract.h). The test compares them with it.

macro_rules! contract {
    ($($name:ident = $text:literal;)*) => {
        $(pub const $name: &str = $text;)*
        #[cfg(test)]
        const ALL: &[(&str, &str)] = &[$((stringify!($name), $text)),*];
    };
}

/// TG_HOME_STATUS
pub const FILE_STATUS: &str = "status";

contract! {
    PATH_SOC_MONITOR = "/sys/devices/platform/soc/f8100000.apb/f8046000.omc";
    PATH_DATA_ROOT = "/data/tinkerglass";
    PATH_CURRENT = "/vendor/tinkerglass/current";
    PATH_INPUT_DIR = "/dev/input";
    PATH_VENDOR_MOUNT = "/vendor";
    PATH_VENDOR_ROOT = "/vendor/tinkerglass";
    PATH_CONFIG = "/data/tinkerglass/config";
    PATH_DATA = "/data/tinkerglass/data";
    PATH_STATE = "/data/tinkerglass/state";
    PATH_LOG = "/data/tinkerglass/log";
    PATH_RUN = "/data/tinkerglass/run";
    FILE_TGD = "bin/tgd";
    FILE_USB_CARD = "usb_card";
    FILE_DISABLED = "disabled";
    FILE_STOP_REQ = "stop.req";
    FILE_SWITCH_REQ = "switch.req";
    FILE_LOG = "tinkerglass.log";
    FILE_HEALTH = "health";
    FILE_INDEX = "index";
    FILE_SETTINGS = "settings";
    FILE_MENU = "menu";
    FILE_LAUNCH = "menu/launch-";
    FILE_POPUP = "display/popup";
    FILE_POPUP_LOCK = "display/popup.lock";
    FILE_GUI_HIDE = "display/gui_hide";
    FILE_GUI_HIDDEN = "display/gui_hidden";
    FILE_OVERLAY = "display/overlay";
    FILE_OVERLAY_LOCK = "display/overlay.lock";
    FILE_UI_BUSY = "display/ui_busy";
    FILE_SESSION = "session";
    FILE_LAST_BOOT = "last_boot";
    FILE_LAST_CRASH = "last_crash";
    FILE_HUB_LOCK = "hub/hub.lock";
    FILE_LINK_LOCK = "link/link.lock";
}

#[cfg(test)]
mod tests {
    #[test]
    fn as_tinkerglass_has_them() {
        let header = concat!(env!("TG_SRC"), "/device/sdk/tg_contract.h");
        let header = std::fs::read_to_string(header).unwrap();
        for (name, text) in super::ALL {
            let line = format!("#define TG_{name} \"{text}\"");
            assert!(header.lines().any(|l| l == line), "{line}");
        }
    }
}
