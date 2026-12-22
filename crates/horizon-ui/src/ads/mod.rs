//! Modernized Ad Center and Ad Launcher modals.

pub mod center;
pub mod launcher;
pub mod toolbar;

pub use center::show_ad_center;
pub use launcher::show_ad_launcher;

use crate::bbcode_render::BBCodeAction;
use crate::modals::ModalAction;

pub(crate) fn forward_bbcode_action(act: BBCodeAction, actions: &mut Vec<ModalAction>) {
    match act {
        BBCodeAction::LeftClickUser(u) => actions.push(ModalAction::OpenProfile(u)),
        BBCodeAction::RightClickUser(u) => actions.push(ModalAction::OpenUserMenu(u)),
        BBCodeAction::JoinChannel(ch) => actions.push(ModalAction::JoinChannel(ch)),
        BBCodeAction::OpenUrl(url) => actions.push(ModalAction::OpenUrl(url)),
        BBCodeAction::OpenMediaLightbox(url) => actions.push(ModalAction::OpenMediaLightbox(url)),
        BBCodeAction::TogglePinEIcon { name, global } => {
            actions.push(ModalAction::TogglePinEIcon { name, global })
        }
        BBCodeAction::VisualizeMeasurement {
            label,
            cm,
            image_url,
        } => actions.push(ModalAction::VisualizeMeasurement {
            label,
            cm,
            subject: None,
            preferred_shape: None,
            image_url,
        }),
    }
}
