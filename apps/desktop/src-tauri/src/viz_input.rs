//! Visualizer input: draw this app's own output (default), or what an external console
//! (Lightkey etc.) sends over Art-Net or sACN — the offline programming visualizer, same patch.
//!
//! Listening is done by `dmx_net` (one receiver for the whole app). Our own packets are always
//! ignored (own CID / own Art-Net sequence numbers), and the input never feeds the DMX outputs.

use crate::state::AppState;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::State;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum VizSource {
    Internal,
    /// Art-Net port-address N -> show universe N+1.
    ArtNet {
        #[serde(default)]
        interface: Option<String>,
    },
    /// sACN universe N -> show universe N (multicast join for 1..=universes).
    Sacn {
        universes: u16,
        #[serde(default)]
        interface: Option<String>,
    },
}

#[tauri::command]
pub fn set_visualizer_source(state: State<'_, Arc<AppState>>, source: VizSource) -> Result<(), String> {
    let st: Arc<AppState> = state.inner().clone();
    {
        let mut input = st.net.input.lock().unwrap();
        *input = match &source {
            VizSource::Sacn { universes, interface } => crate::dmx_net::InputWanted {
                sacn_universes: (1..=(*universes).clamp(1, 64)).collect(),
                interface: interface.as_deref().and_then(|s| s.trim().parse().ok()),
            },
            _ => Default::default(),
        };
    }
    *st.viz_source.lock().unwrap() = source;
    let outputs = st.show().dmx_outputs;
    st.net.update_listening(&outputs);
    Ok(())
}

#[tauri::command]
pub fn visualizer_source(state: State<'_, Arc<AppState>>) -> VizSource {
    state.viz_source.lock().unwrap().clone()
}
