// Pas de fenêtre de console en version finale sous Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod auth;
mod commands;
mod db;
mod error;
mod services;
mod state;
#[cfg(test)]
mod test_support;

use state::AppState;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::init())
        .invoke_handler(tauri::generate_handler![
            commands::setup::app_status,
            commands::setup::setup_owner,
            commands::auth::login,
            commands::auth::logout,
            commands::auth::current_session,
            commands::profiles::list_permissions_catalog,
            commands::profiles::list_profiles,
            commands::profiles::create_profile,
            commands::profiles::update_profile,
            commands::profiles::duplicate_profile,
            commands::profiles::set_profile_active,
            commands::profiles::delete_profile,
            commands::users::list_users,
            commands::users::create_user,
            commands::users::update_user,
            commands::users::set_user_active,
            commands::users::reset_user_password,
            commands::activity::list_activity,
            commands::settings::get_settings,
            commands::settings::update_settings,
            commands::vat::get_vat_percent,
            commands::vat::set_vat_percent,
            commands::vat::list_vat_rates,
            commands::vat::create_vat_rate,
            commands::vat::update_vat_rate,
            commands::vat::set_default_vat_rate,
            commands::vat::set_vat_rate_active,
            commands::vat::delete_vat_rate,
            commands::catalog::list_catalog_entries,
            commands::catalog::create_catalog_entry,
            commands::catalog::rename_catalog_entry,
            commands::catalog::delete_catalog_entry,
            commands::parts::list_parts,
            commands::parts::get_part,
            commands::parts::list_vat_options,
            commands::parts::next_part_reference,
            commands::parts::create_part,
            commands::parts::update_part,
            commands::parts::set_part_active,
            commands::import::import_parts,
            commands::suppliers::list_suppliers,
            commands::suppliers::create_supplier,
            commands::suppliers::update_supplier,
            commands::suppliers::set_supplier_active,
            commands::purchases::create_purchase,
            commands::purchases::list_purchases,
            commands::purchases::get_purchase,
            commands::purchases::cancel_purchase,
            commands::store::get_store_info,
            commands::store::update_store_info,
            commands::sales::preview_sale,
            commands::sales::create_sale,
            commands::sales::list_sales,
            commands::sales::get_sale,
            commands::sales::return_sale_part,
            commands::sales::cancel_sale,
            commands::sales::export_invoice_pdf,
            commands::open_invoices::list_open_invoices,
            commands::open_invoices::get_open_invoice,
            commands::open_invoices::save_open_invoice,
            commands::open_invoices::pay_open_invoice,
            commands::open_invoices::cancel_open_invoice,
            commands::stock::adjust_stock,
            commands::stock::list_stock_movements,
            commands::stock::validate_inventory,
            commands::stock::get_dashboard,
            commands::reports::report_sales_by_period,
            commands::reports::report_sales_by_part,
            commands::reports::report_dormant_parts,
            commands::reports::report_restock_list,
            commands::reports::export_table_file,
            commands::backup::get_backup_settings,
            commands::backup::update_backup_settings,
            commands::backup::list_backups,
            commands::backup::create_backup_now,
            commands::backup::list_recovery_backups,
            commands::backup::restore_backup,
        ])
        .run(tauri::generate_context!())
        .expect("erreur au lancement de MotoStock");
}
