
use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("workspace_members", |table| {
            table
                .foreign_id("workspace_id")
                .references("workspaces")
                .restrict_on_delete();

            table
                .foreign_id("user_id")
                .references("users")
                .restrict_on_delete();

            table.enumeration("role", ["OWNER", "ADMIN", "MEMBER"]);

            table.soft_deletes();
            table.timestamps();

            table.primary(["workspace_id", "user_id"]);

            table.index(["user_id"]);
        })
        .await
}
