//! `ext-workspace-v1` protocol implementation so shells like Noctalia and Waybar
//! can display live per-monitor workspaces and switch workspaces on click.

use std::collections::{HashMap, HashSet};

use smithay::reexports::{
    wayland_protocols::ext::workspace::v1::server::{
        ext_workspace_group_handle_v1::{self, ExtWorkspaceGroupHandleV1, GroupCapabilities},
        ext_workspace_handle_v1::{self, ExtWorkspaceHandleV1, State as WsState, WorkspaceCapabilities},
        ext_workspace_manager_v1::{self, ExtWorkspaceManagerV1},
    },
    wayland_server::{
        backend::{ClientId, GlobalId, ObjectId},
        Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
    },
};

use crate::state::EzwmState;

const WORKSPACE_RANGE: std::ops::RangeInclusive<u32> = 1..=10;

pub struct ExtWorkspaceManagerData;

#[derive(Debug, Clone)]
pub struct ExtWorkspaceGroupData {
    #[allow(dead_code)]
    pub output_name: String,
}

#[derive(Debug, Clone)]
pub struct ExtWorkspaceHandleData {
    pub output_name: String,
    pub ws_num: u32,
}

struct GroupInstance {
    handle: ExtWorkspaceGroupHandleV1,
    entered_outputs: HashSet<ObjectId>,
}

struct WorkspaceInstance {
    handle: ExtWorkspaceHandleV1,
    last_state: Option<WsState>,
}

struct ManagerInstance {
    manager: ExtWorkspaceManagerV1,
    client_id: ClientId,
    groups: HashMap<String, GroupInstance>,
    workspaces: HashMap<(String, u32), WorkspaceInstance>,
    pending_activate: Option<(String, u32)>,
    initialized: bool,
}

pub struct ExtWorkspaceState {
    _global: GlobalId,
    managers: Vec<ManagerInstance>,
}

impl ExtWorkspaceState {
    pub fn new(dh: &DisplayHandle) -> Self {
        let global = dh.create_global::<EzwmState, ExtWorkspaceManagerV1, _>(
            1,
            ExtWorkspaceManagerData,
        );
        Self {
            _global: global,
            managers: Vec::new(),
        }
    }
}

impl GlobalDispatch<ExtWorkspaceManagerV1, ExtWorkspaceManagerData> for EzwmState {
    fn bind(
        state: &mut Self,
        _dh: &DisplayHandle,
        client: &Client,
        resource: New<ExtWorkspaceManagerV1>,
        _global_data: &ExtWorkspaceManagerData,
        data_init: &mut DataInit<'_, Self>,
    ) {
        let manager = data_init.init(resource, ());
        state.ext_workspace.managers.push(ManagerInstance {
            manager,
            client_id: client.id(),
            groups: HashMap::new(),
            workspaces: HashMap::new(),
            pending_activate: None,
            initialized: false,
        });
        state.sync_ext_workspaces();
    }
}

impl Dispatch<ExtWorkspaceManagerV1, ()> for EzwmState {
    fn request(
        state: &mut Self,
        _client: &Client,
        resource: &ExtWorkspaceManagerV1,
        request: ext_workspace_manager_v1::Request,
        _data: &(),
        _dh: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        match request {
            ext_workspace_manager_v1::Request::Commit => {
                let pending = state
                    .ext_workspace
                    .managers
                    .iter_mut()
                    .find(|m| m.manager.id() == resource.id())
                    .and_then(|m| m.pending_activate.take());

                if let Some((output_name, ws_num)) = pending {
                    state.switch_workspace_on_output(&output_name, ws_num);
                }
            }
            ext_workspace_manager_v1::Request::Stop => {
                resource.finished();
                state
                    .ext_workspace
                    .managers
                    .retain(|m| m.manager.id() != resource.id());
            }
            _ => {}
        }
    }
}

impl Dispatch<ExtWorkspaceGroupHandleV1, ExtWorkspaceGroupData> for EzwmState {
    fn request(
        _state: &mut Self,
        _client: &Client,
        _resource: &ExtWorkspaceGroupHandleV1,
        request: ext_workspace_group_handle_v1::Request,
        _data: &ExtWorkspaceGroupData,
        _dh: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        match request {
            ext_workspace_group_handle_v1::Request::CreateWorkspace { .. }
            | ext_workspace_group_handle_v1::Request::Destroy => {}
            _ => {}
        }
    }
}

impl Dispatch<ExtWorkspaceHandleV1, ExtWorkspaceHandleData> for EzwmState {
    fn request(
        state: &mut Self,
        client: &Client,
        _resource: &ExtWorkspaceHandleV1,
        request: ext_workspace_handle_v1::Request,
        data: &ExtWorkspaceHandleData,
        _dh: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        match request {
            ext_workspace_handle_v1::Request::Activate => {
                if let Some(mgr) = state
                    .ext_workspace
                    .managers
                    .iter_mut()
                    .find(|m| m.client_id == client.id())
                {
                    mgr.pending_activate = Some((data.output_name.clone(), data.ws_num));
                }
            }
            ext_workspace_handle_v1::Request::Deactivate
            | ext_workspace_handle_v1::Request::Assign { .. }
            | ext_workspace_handle_v1::Request::Remove
            | ext_workspace_handle_v1::Request::Destroy => {}
            _ => {}
        }
    }
}

impl EzwmState {
    /// Synchronizes all bound `ext-workspace-v1` clients with the current per-monitor
    /// workspace state (active workspace, occupied vs empty/hidden workspaces, outputs).
    pub fn sync_ext_workspaces(&mut self) {
        self.ext_workspace
            .managers
            .retain(|m| m.manager.is_alive());
        if self.ext_workspace.managers.is_empty() {
            return;
        }

        let dh = self.display_handle.clone();
        let outputs = self.outputs.clone();
        let current_output_names: HashSet<String> = outputs.iter().map(|o| o.name()).collect();

        // Snapshot workspace states per output so we can borrow `self.ext_workspace` mutably.
        let mut ws_states: HashMap<(String, u32), WsState> = HashMap::new();
        for out in &outputs {
            let name = out.name();
            let active_num = self
                .workspaces
                .output(&name)
                .map(|o| o.active_ws)
                .unwrap_or(1);
            for num in WORKSPACE_RANGE {
                let is_active = num == active_num;
                let has_windows = self
                    .workspaces
                    .output(&name)
                    .and_then(|o| o.workspaces.get(&num))
                    .is_some_and(|w| !w.is_empty());
                let st = if is_active {
                    WsState::Active
                } else if has_windows {
                    WsState::empty()
                } else {
                    WsState::Hidden
                };
                ws_states.insert((name.clone(), num), st);
            }
        }

        for mgr in &mut self.ext_workspace.managers {
            let Some(client) = mgr.manager.client() else {
                continue;
            };
            let version = mgr.manager.version();
            let mut changed = !mgr.initialized;

            // Remove stale outputs & their workspaces.
            let removed_outputs: Vec<String> = mgr
                .groups
                .keys()
                .filter(|name| !current_output_names.contains(*name))
                .cloned()
                .collect();
            for out_name in removed_outputs {
                if let Some(group) = mgr.groups.remove(&out_name) {
                    for num in WORKSPACE_RANGE {
                        if let Some(ws) = mgr.workspaces.remove(&(out_name.clone(), num)) {
                            group.handle.workspace_leave(&ws.handle);
                            ws.handle.removed();
                        }
                    }
                    group.handle.removed();
                    changed = true;
                }
            }

            // Ensure groups, output_enter links, and workspaces for all live outputs.
            for out in &outputs {
                let out_name = out.name();

                let group_entry = mgr.groups.entry(out_name.clone()).or_insert_with(|| {
                    let handle = client
                        .create_resource::<ExtWorkspaceGroupHandleV1, _, EzwmState>(
                            &dh,
                            version,
                            ExtWorkspaceGroupData {
                                output_name: out_name.clone(),
                            },
                        )
                        .expect("failed to create ext_workspace_group_handle_v1");
                    mgr.manager.workspace_group(&handle);
                    handle.capabilities(GroupCapabilities::empty());
                    changed = true;
                    GroupInstance {
                        handle,
                        entered_outputs: HashSet::new(),
                    }
                });

                for wl_out in out.client_outputs(&client) {
                    if group_entry.entered_outputs.insert(wl_out.id()) {
                        group_entry.handle.output_enter(&wl_out);
                        changed = true;
                    }
                }

                let group_handle = group_entry.handle.clone();
                for num in WORKSPACE_RANGE {
                    let key = (out_name.clone(), num);
                    let desired_state = ws_states
                        .get(&key)
                        .copied()
                        .unwrap_or(WsState::Hidden);

                    let ws_entry = mgr.workspaces.entry(key).or_insert_with(|| {
                        let handle = client
                            .create_resource::<ExtWorkspaceHandleV1, _, EzwmState>(
                                &dh,
                                version,
                                ExtWorkspaceHandleData {
                                    output_name: out_name.clone(),
                                    ws_num: num,
                                },
                            )
                            .expect("failed to create ext_workspace_handle_v1");
                        mgr.manager.workspace(&handle);
                        handle.id(format!("{out_name}:{num}"));
                        handle.name(num.to_string());
                        handle.coordinates((num - 1).to_ne_bytes().to_vec());
                        handle.capabilities(WorkspaceCapabilities::Activate);
                        group_handle.workspace_enter(&handle);
                        changed = true;
                        WorkspaceInstance {
                            handle,
                            last_state: None,
                        }
                    });

                    if ws_entry.last_state != Some(desired_state) {
                        ws_entry.handle.state(desired_state);
                        ws_entry.last_state = Some(desired_state);
                        changed = true;
                    }
                }
            }

            if changed {
                mgr.initialized = true;
                mgr.manager.done();
            }
        }
    }
}
