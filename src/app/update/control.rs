//! How the application handles `ControlMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::app::control::ReplySend;
use crate::ui::messages::ControlMsg;

impl OpenCADStudio {
    pub(super) fn update_control(&mut self, msg: ControlMsg) -> Task<Message> {
        match msg {
            ControlMsg::Request(envelope) => {
                // Mirror the automation trail into the message list so the
                // person at the screen can review what clients asked and
                // where it failed — the JSON reply alone reaches only the
                // caller. High-frequency polls are traffic, not activity.
                let op = envelope.request["op"].as_str().unwrap_or("").to_owned();
                let (response, task) = self.control_request(envelope.request);
                if !matches!(
                    op.as_str(),
                    "" | "state" | "hello" | "operation" | "events" | "capabilities"
                ) {
                    if response["ok"] == false {
                        let code = response["code"].as_str().unwrap_or("failed");
                        let detail = response["error"].as_str().unwrap_or("");
                        self.command_line
                            .push_error(&format!("automation {op}: {code} — {detail}"));
                    } else if matches!(
                        response["status"].as_str(),
                        Some("completed" | "cancelled" | "waiting_input")
                    ) && !matches!(
                        op.as_str(),
                        // These already narrate themselves in richer lines.
                        "user_select" | "getpoint" | "cancel"
                    ) {
                        self.command_line.push_info(&format!(
                            "automation {op}: {}",
                            response["status"].as_str().unwrap_or("")
                        ));
                    }
                }
                envelope.reply.send(response);
                task
            }
            ControlMsg::Step(id, message) => self.control_step(id, *message),
            ControlMsg::TaskDone(id) => {
                self.control_task_done(&id);
                Task::none()
            }
            ControlMsg::Screenshot(path, screenshot) => {
                self.control_screenshot(path, screenshot);
                Task::none()
            }
            ControlMsg::OffscreenCaptureDone(result) => {
                self.control_offscreen_capture_done(result);
                Task::none()
            }
            ControlMsg::CaptureFrame { redrew } => self.on_control_capture_frame(redrew),
            ControlMsg::Toggle => {
                self.control.enabled = !self.control.enabled;
                self.control.start_enabled = self.control.enabled;
                self.persist_settings_if_changed();
                Task::none()
            }
            ControlMsg::CopySetup => {
                let (config, add_line) = mcp_client_setup();
                self.command_line
                    .push_info(crate::t!("MCP client setup copied to the clipboard").as_ref());
                for line in add_line.lines().chain(config.lines()) {
                    self.command_line.push_info(line);
                }
                crate::sys::clipboard_write(config)
            }
        }
    }
}
