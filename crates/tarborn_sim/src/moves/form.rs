//! The body's size: Shrink makes Tar small, letting go springs it back.

use super::FormParams;
use crate::DT;
use crate::blob::Blob;
use crate::form::Form;

/// Moves the body's size toward what `shrink_held` asks for and names the
/// form it is in.
pub fn step(form: &mut Form, blob: &mut Blob, shrink_held: bool, params: &FormParams) {
    let drop = 1.0 - params.shrink_scale;
    if shrink_held {
        blob.scale = (blob.scale - drop / params.shrink_time * DT).max(params.shrink_scale);
        *form = if blob.scale <= params.shrink_scale {
            Form::Shrunk
        } else {
            Form::Shrinking
        };
    } else {
        blob.scale = (blob.scale + drop / params.expand_time * DT).min(1.0);
        *form = if blob.scale >= 1.0 {
            Form::Normal
        } else {
            Form::Expanding
        };
    }
}
