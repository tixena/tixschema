//! The `VaultService` dispatcher, expanded out of the transport's macro into a module this
//! harness names.

mod streaming {
    use super::*;

    streams_here!();
}

pub mod driving {
    use super::*;
    use crate::mcp_group_rows::{Recorder, Step, http_json};
    use crate::mcp_group_service::Stand;
    use crate::mcp_streams::{Recorded, through};
    use crate::mcp_writer_rows::ready_output;
    use alloc::collections::VecDeque;
    use serde_json::{Value, json};

    driven!(());
}

vault_service_mcp_dispatcher!();
