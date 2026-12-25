use super::*;

#[derive(Clone, Debug)]
pub struct PasskeyPrompt {
    pub request: u64,
    /// A host, such as `example.com`.
    pub site: String,
    pub step: PasskeyStep,
}

#[derive(Clone, Debug)]
pub enum PasskeyStep {
    /// An empty list of accounts means that the browser has no passkey for the site.
    Choice {
        kind: PasskeyChoiceKind,
        options: Vec<String>,
    },
    /// Touch a security key, or scan the QR code with a phone. Only a cancel answers this step.
    SecurityKey {
        creating: bool,
        qr_code: Option<QrCode>,
    },
    Pin(PinReason),
    /// Why the ceremony cannot continue. This step needs no answer.
    Message(PasskeyMessage),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasskeyChoiceKind {
    Account,
    /// The last option is a security key.
    AccountOrSecurityKey,
    /// The user can continue to type in the form field.
    AccountForFormControl,
    /// Where to create a passkey.
    Authenticator,
    /// The system did not verify the user. The options are other ways to continue.
    OtherWaysToSignIn,
    OtherWaysToCreate,
    /// The system did not read its passkeys. The options are other ways to continue.
    PasskeysNotRead,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinReason {
    SecurityKeyRequired,
    SecurityKeyWrong,
    /// The user sets a new PIN for the passkeys that the browser stores.
    NewBrowserPin,
    BrowserPinRequired,
    BrowserPinWrong,
}

impl PinReason {
    pub fn shortest_pin(self) -> usize {
        match self {
            PinReason::SecurityKeyRequired | PinReason::SecurityKeyWrong => 4,
            PinReason::NewBrowserPin
            | PinReason::BrowserPinRequired
            | PinReason::BrowserPinWrong => sys::LB_SHORTEST_BROWSER_PIN,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasskeyMessage {
    SecurityKeyHasNoPasskey,
    SecurityKeyAlreadyHasPasskey,
    SecurityKeyPinBlocked,
    SecurityKeyNotSupported,
    PhoneHasNoPasskey,
    PhoneAlreadyHasPasskey,
    PhoneNotSupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhoneState {
    ShowsQrCode,
    BluetoothIsOff,
    BluetoothIsNotAllowed,
    NoBluetooth,
    Connecting,
    WaitingForUser,
}

/// `modules` holds the modules row by row. `true` is a dark module.
#[derive(Clone, Debug)]
pub struct QrCode {
    pub size: usize,
    pub modules: Vec<bool>,
}

impl QrCode {
    /// `None` when the modules do not make a square of a QR code size. A QR code has from 21 to 177 modules on a side.
    pub(in crate::engine) fn from_modules(modules: &[u8]) -> Option<Self> {
        let size = (21..=177)
            .step_by(4)
            .find(|size| size * size == modules.len())?;
        Some(Self {
            size,
            modules: modules.iter().map(|module| *module != 0).collect(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PasskeyAnswer {
    /// The user cancelled or closed the step.
    Nothing,
    Choice(u32),
    Pin(String),
}
