
use laravel::db;
use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("workspaces", |table| {
            table.id();

            table
                .uuid("public_id")
                .default(db::raw!("gen_random_uuid()"))
                .unique();

            table
                .foreign_id("owner_id")
                .references("users")
                .restrict_on_delete();

            table.string("name");
            table.string("slug");

            table.enumeration("type", ["PERSONAL", "TEAM"]);

            table.timestamp("archived_at").nullable();
            table.soft_deletes();
            table.timestamps();

            table.index(["owner_id"]);
        })
        .await
}
