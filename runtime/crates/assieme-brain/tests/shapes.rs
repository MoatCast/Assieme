//! One call per way the brain's modules call each other's public functions, compiled and never run. A failure to
//! compile is a declaration that no longer fits its callers.
#![cfg(unix)]
#![allow(dead_code, unused_must_use, clippy::let_underscore_future, clippy::let_unit_value)]
use assieme_brain::*;

fn any<T>() -> T {
    unreachable!()
}

/// From cli.
fn actions_handlers_0() {
    let _ = actions::handlers(any());
}

/// From improve.
fn activity_undone_1() {
    let _ = activity::undone(any());
}

/// From cli.
fn activity_register_merge_2() {
    let _ = activity::register_merge(any());
}

/// From review.
fn adapters_rows_3() {
    let _ = adapters::rows(any());
}

/// From review.
fn adapters_text_of_4() {
    let _ = adapters::text_of(any());
}

/// From teammap.
fn adapters_claude_code_5() {
    let _ = adapters::claude_code(any(), any(), any(), None, None, any(), None);
}

/// From teammap.
fn adapters_codex_6() {
    let _ = adapters::codex(any(), any(), any(), None);
}

/// From teammap.
fn adapters_gemini_7() {
    let _ = adapters::gemini(any(), any(), any());
}

/// From teammap.
fn adapters_opencode_8() {
    let _ = adapters::opencode(any(), any(), any());
}

/// From panes.
fn adapters_program_9() {
    let _ = adapters::program(any());
}

/// From teammap.
fn agenttools_find_10() {
    let _ = agenttools::find(any(), any(), any());
}

/// From teammap.
fn agenttools_for_agent_11() {
    let _ = agenttools::for_agent(any(), any(), any());
}

/// From teammap.
fn agenttools_restart_12() {
    let _ = agenttools::restart(any(), any(), any(), any());
}

/// From teammap.
fn agenttools_set_tools_13() {
    let _ = agenttools::set_tools(any(), any(), any(), any(), any());
}

/// From teammap.
fn agenttools_suggest_14() {
    let _ = agenttools::suggest(any(), any(), any(), any());
}

/// From activity.
fn agenttools_undo_15() {
    let _ = agenttools::undo(any());
}

/// From cli.
fn answers_new_16() {
    let _ = answers::Answers::new();
}

/// From newteam.
fn ask_ask_agent_17() {
    let _ = ask::ask_agent(any(), any(), any(), any(), any());
}

/// From answers, newteam.
fn ask_first_json_18() {
    let _ = ask::first_json(any());
}

/// From newteam.
fn ask_installed_19() {
    let _ = ask::installed();
}

/// From team.
fn bridge_bind_20() {
    let _ = bridge::bind(any(), any());
}

/// From team.
fn bridge_issue_21() {
    let _ = bridge::issue();
}

/// From team.
fn bridge_port_22() {
    let _ = bridge::port();
}

/// From cli.
fn bridge_prune_23() {
    let _ = bridge::prune(any());
}

/// From team.
fn bridge_revoke_24() {
    let _ = bridge::revoke(any());
}

/// From serve.
fn bridge_start_25() {
    let _ = bridge::start(any(), any());
}

/// From mcptools.
fn brief_add_26() {
    let _ = brief::add(any(), any(), any(), any(), any(), None);
}

/// From mcptools, panes.
fn brief_add_27() {
    let _ = brief::add(any(), any(), any(), any(), any(), None);
}

/// From mcptools.
fn brief_text_28() {
    let _ = brief::text(any(), any());
}

/// From mcptools.
fn bringover_draft_29() {
    let _ = bringover::draft(any(), any());
}

/// From cli.
fn bringover_find_30() {
    let _ = bringover::find(any());
}

/// From cli.
fn bringover_not_running_31() {
    let _ = bringover::not_running(any(), any());
}

/// From cli.
fn bringover_started_32() {
    let _ = bringover::started(any(), any(), any(), any(), any(), any(), any());
}

/// From cli.
fn bringover_workspaces_33() {
    let _ = bringover::workspaces(any());
}

/// From teammap.
fn budget_check_34() {
    let _ = budget::check(any(), any(), any(), any(), any(), None);
}

/// From mcptools.
fn budget_hold_35() {
    let _ = budget::hold(any(), any(), any(), any());
}

/// From panes.
fn budget_resume_36() {
    let _ = budget::resume(any(), any(), any(), any(), any(), any(), any());
}

/// From teammap.
fn budget_set_limits_37() {
    let _ = budget::set_limits(any(), any(), any(), any(), any(), any(), None, None);
}

/// From teammap.
fn budget_teams_38() {
    let _ = budget::teams();
}

/// From teammap.
fn budget_view_39() {
    let _ = budget::view(any(), any(), any(), any());
}

/// From cli.
fn connect_handlers_40() {
    let _ = connect::handlers();
}

/// From setup.
fn container_build_command_41() {
    let _ = container::build_command(any());
}

/// From setup.
fn container_state_42() {
    let _ = container::state(any());
}

/// From improve.
fn detect_live_findings_43() {
    let _ = detect::live_findings(any(), any());
}

/// From teammap.
fn fixes_attempted_44() {
    let _ = fixes::attempted(any(), any());
}

/// From teammap.
fn fixes_check_outcomes_45() {
    let _ = fixes::check_outcomes(any(), any(), None, any());
}

/// From teammap.
fn fixes_check_until_46() {
    let _ = fixes::check_until(any());
}

/// From mcptools.
fn fixes_hold_47() {
    let _ = fixes::hold(any(), any(), any(), any());
}

/// From teammap.
fn fixes_measure_48() {
    let _ = fixes::measure(any(), any(), any());
}

/// From teammap.
fn fixes_pane_fix_49() {
    let _ = fixes::pane_fix(any(), any(), any());
}

/// From teammap.
fn fixes_paused_teams_50() {
    let _ = fixes::paused_teams();
}

/// From teammap.
fn fixes_problem_key_51() {
    let _ = fixes::problem_key(any(), any(), any(), any());
}

/// From teammap.
fn fixes_refused_command_52() {
    let _ = fixes::refused_command(any());
}

/// From teammap.
fn fixes_resume_53() {
    let _ = fixes::resume(any(), any(), any(), None, None, any());
}

/// From teammap.
fn fixes_start_tokens_54() {
    let _ = fixes::start_tokens(any(), any(), any(), any(), any());
}

/// From mcptools.
fn herdr_draft_55() {
    let _ = herdr::draft(any());
}

/// From teammap.
fn improve_apply_56() {
    let _ = improve::apply(any(), any(), any(), None, None, None);
}

/// From teammap.
fn improve_check_57() {
    let _ = improve::check(any(), any(), None, None, None);
}

/// From activity.
fn improve_undo_58() {
    let _ = improve::undo(any(), any());
}

/// From herdr.
fn launch_check_model_effort_59() {
    let _ = launch::check_model_effort(any(), None, any());
}

/// From bringover.
fn launch_check_model_effort_60() {
    let _ = launch::check_model_effort(any(), any(), None);
}

/// From activity.
fn launch_unmerge_61() {
    let _ = launch::unmerge(any());
}

/// From serve, teammap.
fn limits_read_62() {
    let _ = limits::read(any(), any(), any());
}

/// From review.
fn live_log_63() {
    let _ = live::log(any(), any());
}

/// From menubar.
fn live_announce_64() {
    let _ = live::announce(any(), any(), any(), any(), any());
}

/// From cli.
fn live_announce_65() {
    let _ = live::announce(any(), any(), any(), any(), any());
}

/// From review.
fn live_log_path_66() {
    let _ = live::log_path();
}

/// From cli.
fn live_notify_67() {
    let _ = live::notify(any(), any());
}

/// From menubar, teammap.
fn live_recent_actions_68() {
    let _ = live::recent_actions(None, any());
}

/// From activity, fixes, improve, teammap.
fn live_recent_actions_69() {
    let _ = live::recent_actions(any(), any());
}

/// From teammap.
fn live_record_70() {
    let _ = live::record(any());
}

/// From fixes.
fn live_record_71() {
    let _ = live::record(live::Record {
        action: any(),
        address: any(),
        agent: any(),
        by: any(),
        log: any(),
        now: any(),
        reason: any(),
        team: any(),
        ..Default::default()
    });
}

/// From mcptools, newteam, tasks.
fn live_record_72() {
    let _ = live::record(live::Record {
        action: any(),
        address: any(),
        agent: any(),
        reason: any(),
        team: any(),
        ..Default::default()
    });
}

/// From bringover.
fn live_record_73() {
    let _ =
        live::record(live::Record { action: any(), agent: any(), reason: any(), team: any(), ..Default::default() });
}

/// From budget.
fn live_record_74() {
    let _ = live::record(live::Record {
        action: any(),
        agent: any(),
        by: any(),
        detail: any(),
        log: any(),
        now: any(),
        failed: any(),
        reason: any(),
        team: any(),
        ..Default::default()
    });
}

/// From review.
fn live_record_75() {
    let _ = live::record(live::Record {
        action: any(),
        agent: any(),
        by: any(),
        detail: any(),
        log: any(),
        failed: any(),
        reason: any(),
        team: any(),
        ..Default::default()
    });
}

/// From schedule.
fn live_record_76() {
    let _ = live::record(live::Record {
        action: any(),
        agent: any(),
        by: any(),
        detail: any(),
        now: any(),
        failed: any(),
        reason: any(),
        team: any(),
        ..Default::default()
    });
}

/// From newteam.
fn live_record_77() {
    let _ = live::record(live::Record {
        action: any(),
        agent: any(),
        by: any(),
        detail: any(),
        failed: any(),
        reason: any(),
        team: any(),
        ..Default::default()
    });
}

/// From fixes.
fn live_record_78() {
    let _ = live::record(live::Record {
        action: any(),
        agent: any(),
        by: any(),
        log: any(),
        now: any(),
        reason: any(),
        team: any(),
        ..Default::default()
    });
}

/// From budget, fixes.
fn live_record_79() {
    let _ = live::record(live::Record {
        action: any(),
        agent: any(),
        by: any(),
        log: any(),
        now: any(),
        reason: any(),
        team: any(),
        ..Default::default()
    });
}

/// From teammap.
fn live_record_80() {
    let _ = live::record(live::Record {
        action: any(),
        agent: any(),
        by: any(),
        now: any(),
        reason: any(),
        team: any(),
        ..Default::default()
    });
}

/// From activity.
fn live_record_81() {
    let _ = live::record(live::Record {
        action: any(),
        agent: any(),
        log: any(),
        now: any(),
        reason: any(),
        ..Default::default()
    });
}

/// From agenttools.
fn live_record_82() {
    let _ =
        live::record(live::Record { action: any(), agent: any(), reason: any(), team: any(), ..Default::default() });
}

/// From activity.
fn live_record_83() {
    let _ = live::record(live::Record {
        action: any(),
        agent: any(),
        log: any(),
        now: any(),
        reason: any(),
        ..Default::default()
    });
}

/// From improve.
fn live_record_84() {
    let _ = live::record(live::Record {
        action: any(),
        agent: any(),
        log: any(),
        now: any(),
        reason: any(),
        team: any(),
        ..Default::default()
    });
}

/// From activity.
fn live_record_85() {
    let _ = live::record(live::Record {
        action: any(),
        agent: any(),
        log: any(),
        now: any(),
        reason: any(),
        team: any(),
        ..Default::default()
    });
}

/// From budget.
fn live_record_86() {
    let _ = live::record(live::Record {
        action: any(),
        agent: any(),
        log: any(),
        now: any(),
        reason: any(),
        team: any(),
        ..Default::default()
    });
}

/// From schedule.
fn live_record_87() {
    let _ = live::record(live::Record {
        action: any(),
        agent: any(),
        now: any(),
        reason: any(),
        team: any(),
        ..Default::default()
    });
}

/// From agenttools.
fn live_record_88() {
    let _ = live::record(live::Record {
        action: any(),
        agent: any(),
        failed: any(),
        reason: any(),
        team: any(),
        ..Default::default()
    });
}

/// From teammap.
fn live_record_89() {
    let _ =
        live::record(live::Record { action: any(), agent: any(), reason: any(), team: any(), ..Default::default() });
}

/// From agenttools, schedule, teammap.
fn live_record_90() {
    let _ =
        live::record(live::Record { action: any(), agent: any(), reason: any(), team: any(), ..Default::default() });
}

/// From teammap.
fn live_record_91() {
    let _ =
        live::record(live::Record { action: any(), agent: any(), reason: any(), team: any(), ..Default::default() });
}

/// From panes.
fn live_record_92() {
    let _ = live::record(live::Record {
        action: any(),
        address: any(),
        agent: any(),
        by: any(),
        detail: any(),
        log: any(),
        now: any(),
        failed: any(),
        reason: any(),
        team: any(),
        ..Default::default()
    });
}

/// From fixes.
fn live_record_93() {
    let _ = live::record(live::Record {
        action: any(),
        address: any(),
        agent: any(),
        by: any(),
        detail: any(),
        log: any(),
        now: any(),
        failed: any(),
        reason: any(),
        team: any(),
        ..Default::default()
    });
}

/// From cli.
fn live_record_delivery_94() {
    let _ = live::record_delivery(any(), any(), any());
}

/// From cli.
fn live_record_given_up_95() {
    let _ = live::record_given_up(any(), any());
}

/// From panes.
fn live_suggest_96() {
    let _ = live::suggest(any(), any(), any(), any(), any(), any(), any());
}

/// From cli.
fn machine_tick_97() {
    let _ = machine::tick(any(), None);
}

/// From cli.
fn menubar_new_98() {
    let _ = menubar::Menubar::new(any(), any());
}

/// From adapters, limits, machine, status.
fn model_parse_ts_99() {
    let _ = model::parse_ts(any());
}

/// From mcptools.
fn musicians_assign_100() {
    let _ = musicians::assign(any());
}

/// From cli.
fn newteam_new_101() {
    let _ = newteam::Starter::new(any(), any(), any());
}

/// From herdr, mcpserver, schedule.
fn newteam_as_preset_102() {
    let _ = newteam::as_preset(any(), any(), None);
}

/// From review.
fn newteam_rewrite_role_103() {
    let _ = newteam::rewrite_role(any(), any(), any());
}

/// From mcptools, schedule.
fn newteam_role_dict_104() {
    let _ = newteam::role_dict(any());
}

/// From teammap.
fn newteam_band_105() {
    let _ = newteam::band(any(), any());
}

/// From review.
fn newteam_clear_worktree_106() {
    let _ = newteam::clear_worktree(any(), any());
}

/// From activity, mcptools, teammap.
fn newteam_forget_role_107() {
    let _ = newteam::forget_role(any(), any());
}

/// From bringover, herdr, mcpserver, mcptools.
fn newteam_kind_brief_108() {
    let _ = newteam::kind_brief(any());
}

/// From herdr.
fn newteam_model_options_109() {
    let _ = newteam::model_options();
}

/// From cli.
fn newteam_presets_110() {
    let _ = newteam::presets(None);
}

/// From mcptools, schedule.
fn newteam_project_check_111() {
    let _ = newteam::project_check(any());
}

/// From teammap.
fn newteam_roster_112() {
    let _ = newteam::roster(any(), None);
}

/// From mcptools, schedule.
fn newteam_roster_113() {
    let _ = newteam::roster(any(), any());
}

/// From teammap.
fn newteam_set_musician_114() {
    let _ = newteam::set_musician(any(), any(), any(), any());
}

/// From remote, schedule.
fn newteam_team_name_115() {
    let _ = newteam::team_name(any(), any());
}

/// From activity, bringover, cli, mcptools, schedule.
fn newteam_teams_dir_116() {
    let _ = newteam::teams_dir();
}

/// From herdr, mcptools.
fn newteam_validate_117() {
    let _ = newteam::validate(any());
}

/// From connect.
fn plugin_build_118() {
    let _ = plugin::build(any());
}

/// From mcptools.
fn preset_keys_119() {
    let _ = preset::keys();
}

/// From mcptools, schedule.
fn preset_load_120() {
    let _ = preset::load(any(), any());
}

/// From cli, review.
fn preset_load_121() {
    let _ = preset::load(any(), any());
}

/// From activity, improve, mcpserver.
fn preset_practices_122() {
    let _ = preset::practices(any());
}

/// From activity.
fn preset_rule_on_123() {
    let _ = preset::rule_on(any(), any());
}

/// From improve.
fn preset_rules_on_124() {
    let _ = preset::rules_on(any());
}

/// From cli.
fn preview_new_125() {
    let _ = preview::Previews::new(any());
}

/// From team.
fn prompts_first_run_keys_126() {
    let _ = prompts::first_run_keys(any());
}

/// From team.
fn prompts_hook_review_127() {
    let _ = prompts::hook_review(any());
}

/// From team.
fn prompts_trust_keys_128() {
    let _ = prompts::trust_keys(any());
}

/// From improve.
fn quiet_drop_129() {
    let _ = quiet::forget_delivered(any());
}

/// From schedule.
fn quiet_path_130() {
    let _ = quiet::path(any());
}

/// From brief.
fn quiet_path_131() {
    let _ = quiet::path(any());
}

/// From brief, budget, fixes, reports, schedule, tasks.
fn quiet_read_json_132() {
    let _ = quiet::read_json(any(), any());
}

/// From mcptools.
fn quiet_real_133() {
    let _ = quiet::real(any());
}

/// From brief, budget, connect, fixes, mcptools, menubar, preview, remote, reports, schedule, tasks.
fn quiet_write_json_134() {
    let _ = quiet::write_json(any(), any());
}

/// From cli.
fn quiet_deliver_135() {
    let _ = quiet::deliver(any(), None, any(), any());
}

/// From cli, mcptools.
fn quiet_deliverer_alive_136() {
    let _ = quiet::deliverer_alive(None);
}

/// From cli, improve, teammap.
fn quiet_held_137() {
    let _ = quiet::held();
}

/// From mcptools.
fn quiet_hold_note_138() {
    let _ = quiet::hold_note(any(), any(), any(), any(), any(), None, any(), any());
}

/// From improve.
fn quiet_hold_note_139() {
    let _ = quiet::hold_note(any(), any(), any(), None, None, None, any(), any());
}

/// From activity.
fn quiet_hold_note_140() {
    let _ = quiet::hold_note(any(), any(), any(), any(), any(), None, any(), any());
}

/// From cli, runtime.
fn quiet_install_141() {
    let _ = quiet::install();
}

/// From activity, live, mcptools, teammap.
fn quiet_is_quiet_142() {
    let _ = quiet::is_quiet(any(), any());
}

/// From teammap.
fn quiet_opted_out_143() {
    let _ = quiet::opted_out(any(), any());
}

/// From cli, teammap.
fn quiet_pairs_144() {
    let _ = quiet::pairs();
}

/// From teammap.
fn quiet_savings_145() {
    let _ = quiet::savings(any(), any(), any(), any());
}

/// From activity.
fn quiet_set_pair_146() {
    let _ = quiet::set_pair(any(), any(), any(), any());
}

/// From teammap.
fn quiet_set_pair_147() {
    let _ = quiet::set_pair(any(), any(), any(), any());
}

/// From teammap.
fn quiet_set_pair_148() {
    let _ = quiet::set_pair(any(), any(), any(), any());
}

/// From cli, launch.
fn quiet_shim_dir_149() {
    let _ = quiet::shim_dir();
}

/// From cli.
fn quiet_shim_main_150() {
    let _ = quiet::shim_main(any(), None, None);
}

/// From antigravity, connect, fixes, mcptools, menubar, preview, remote, reports, tasks.
fn quiet_state_dir_151() {
    let _ = quiet::state_dir();
}

/// From cli.
fn quiet_uninstall_152() {
    let _ = quiet::uninstall();
}

/// From mcptools.
fn quiet_urgent_153() {
    let _ = quiet::urgent(any());
}

/// From cli.
fn remote_new_154() {
    let _ = remote::Remotes::new(any());
}

/// From cli.
fn remote_call_main_155() {
    let _ = remote::call_main(any(), None);
}

/// From cli.
fn remote_remote_handlers_156() {
    let _ = remote::remote_handlers();
}

/// From teammap.
fn report_aggregate_157() {
    let _ = report::aggregate(any(), any(), any(), any(), any());
}

/// From panes.
fn reports_clear_158() {
    let _ = reports::clear(any(), any());
}

/// From panes.
fn reports_current_159() {
    let _ = reports::current(any(), any(), any());
}

/// From mcptools.
fn reports_noted_160() {
    let _ = reports::noted(any(), any());
}

/// From mcptools.
fn reports_running_turn_161() {
    let _ = reports::running_turn(any());
}

/// From mcptools.
fn reports_save_162() {
    let _ = reports::save(any(), any(), any(), any(), None, any());
}

/// From cli.
fn review_new_163() {
    let _ = review::Review::new(any(), any());
}

/// From launch.
fn review_test_command_164() {
    let _ = review::test_command(any());
}

/// From status.
fn rules_explain_165() {
    let _ = rules::explain(any(), any(), any(), any(), None);
}

/// From adapters.
fn rules_explain_166() {
    let _ = rules::explain(any(), any(), any(), any(), any());
}

/// From adapters, status.
fn rules_load_167() {
    let _ = rules::load(any(), any());
}

/// From cli, mcpserver.
fn runtime_new_168() {
    let _ = runtime::Runtime::new(any(), None);
}

/// From ask, preview, remote, review, scripts.
fn runtime_clean_env_169() {
    let _ = runtime::clean_env(any());
}

/// From cli.
fn schedule_new_170() {
    let _ = schedule::Scheduler::new(any(), any(), any(), any());
}

/// From cli.
fn schedule_load_171() {
    let _ = schedule::load();
}

/// From review.
fn scripts_allowed_172() {
    let _ = scripts::allowed(any(), any(), any());
}

/// From preview.
fn scripts_env_173() {
    let _ = scripts::env(any());
}

/// From bringover, preview.
fn scripts_rewrite_174() {
    let _ = scripts::rewrite(any());
}

/// From review.
fn scripts_run_175() {
    let _ = scripts::run(any(), any(), any(), None, any());
}

/// From live.
fn serve_caller_176() {
    let _ = serve::caller();
}

/// From bridge.
fn serve_handle_177() {
    let _ = serve::handle(any(), any());
}

/// From teammap.
fn settings_check_178() {
    let _ = settings::check(any(), any());
}

/// From activity, cli, improve, mcptools, menubar, newteam, schedule, serve, teammap.
fn settings_load_179() {
    let _ = settings::load(None);
}

/// From serve.
fn settings_migrate_180() {
    let _ = settings::migrate(None);
}

/// From menubar.
fn settings_set_value_181() {
    let _ = settings::set_value(any(), any(), None);
}

/// From activity, menubar, teammap.
fn settings_set_value_182() {
    let _ = settings::set_value(any(), any(), None);
}

/// From detect, panes, status.
fn settings_threshold_183() {
    let _ = settings::threshold(any());
}

/// From antigravity, herdr, launch.
fn setup_agent_path_184() {
    let _ = setup::agent_path(any());
}

/// From newteam.
fn setup_folder_preview_185() {
    let _ = setup::folder_preview(any());
}

/// From newteam.
fn setup_git_ready_186() {
    let _ = setup::git_ready();
}

/// From cli.
fn setup_handlers_187() {
    let _ = setup::handlers(any());
}

/// From newteam.
fn setup_too_broad_188() {
    let _ = setup::too_broad(any());
}

/// From newteam.
fn setup_uncommitted_189() {
    let _ = setup::uncommitted(any());
}

/// From teammap.
fn status_collect_190() {
    let _ = status::collect(any(), any(), any(), any(), any(), any(), None);
}

/// From cli, serve.
fn status_collect_191() {
    let _ = status::collect(any(), any(), any(), any(), any(), any(), None);
}

/// From cli.
fn status_collect_192() {
    let _ = status::collect(any(), any(), any(), any(), any(), any(), None);
}

/// From panes, teammap.
fn status_memory_limit_193() {
    let _ = status::memory_limit(any());
}

/// From activity, budget, cli, fixes, improve, mcptools, menubar, review, tasks, teammap.
fn status_now_utc_194() {
    let _ = status::now_utc();
}

/// From cli, menubar, panes, serve.
fn status_owner_queue_195() {
    let _ = status::owner_queue(any(), any());
}

/// From teammap.
fn status_recent_actions_196() {
    let _ = status::recent_actions(any(), any(), any(), any());
}

/// From cli, serve.
fn status_running_cwds_197() {
    let _ = status::running_cwds();
}

/// From cli, menubar, panes, serve.
fn status_stalls_198() {
    let _ = status::stalls(any(), any());
}

/// From serve.
fn status_summary_199() {
    let _ = status::summary(any());
}

/// From cli.
fn status_to_json_200() {
    let _ = status::to_json(any(), any());
}

/// From cli.
fn status_to_text_201() {
    let _ = status::to_text(any(), any());
}

/// From cli.
fn tasks_new_202() {
    let _ = tasks::Board::new(any(), any(), any());
}

/// From bringover.
fn tasks_add_203() {
    let _ = tasks::add(any(), any(), any(), any(), None);
}

/// From teammap.
fn tasks_board_204() {
    let _ = tasks::board(any());
}

/// From review.
fn tasks_discarded_205() {
    let _ = tasks::discarded(any(), any(), None);
}

/// From cli, schedule.
fn tasks_fresh_206() {
    let _ = tasks::fresh(any(), any());
}

/// From review.
fn tasks_merged_207() {
    let _ = tasks::merged(any(), any(), any(), any(), None);
}

/// From bringover.
fn tasks_move_208() {
    let _ = tasks::r#move(any(), any(), any(), None, any(), None);
}

/// From review.
fn tasks_unmerged_209() {
    let _ = tasks::unmerged(any(), any(), None);
}

/// From review.
fn team_start_210() {
    let _ = team::start(any(), any(), any(), any(), any());
}

/// From cli.
fn team_start_211() {
    let _ = team::start(any(), any(), any(), any(), any());
}

/// From cli, remote, serve.
fn team_status_212() {
    let _ = team::status(any(), None);
}

/// From cli, remote, schedule.
fn team_status_213() {
    let _ = team::status(any(), any());
}

/// From activity, cli, schedule, teammap.
fn team_stop_214() {
    let _ = team::stop(any(), any());
}

/// From cli.
fn teammap_new_215() {
    let _ = teammap::Brain::new(any(), any(), any(), any(), any());
}

/// From improve.
fn teammap_team_report_216() {
    let _ = teammap::team_report(any(), any(), any());
}

/// From serve.
fn teammap_found_groups_217() {
    let _ = teammap::found_groups(any(), any(), any());
}

/// From serve.
fn teammap_group_of_218() {
    let _ = teammap::group_of(any(), any());
}

/// From serve.
fn teammap_is_own_session_219() {
    let _ = teammap::is_own_session(any());
}

/// From mcptools.
fn teammap_needs_you_220() {
    let _ = teammap::needs_you(any());
}

/// From herdr.
fn worktree_git_221() {
    let _ = worktree::git(any(), any());
}

/// From herdr.
fn worktree_git_222() {
    let _ = worktree::git(any(), any());
}

/// From review.
fn worktree_is_clone_223() {
    let _ = worktree::is_clone(any());
}

/// From review.
fn worktree_sync_224() {
    let _ = worktree::sync(any());
}

/// From review.
fn worktree_tool_name_225() {
    let _ = worktree::tool_name(any());
}
