
use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // 1. A slug remains reserved while its workspace is archived.
    // Soft-deleting a TEAM workspace releases the slug.
    tx.query(
        r#"
        CREATE UNIQUE INDEX workspaces_slug_unique_not_deleted
        ON public.workspaces (slug)
        WHERE deleted_at IS NULL
        "#,
    )
    .statement()
    .await?;

    // 2. A user may have only one PERSONAL workspace.
    // This also reserves the personal workspace if it is soft-deleted.
    tx.query(
        r#"
        CREATE UNIQUE INDEX workspaces_one_personal_per_owner
        ON public.workspaces (owner_id)
        WHERE type = 'PERSONAL'
        "#,
    )
    .statement()
    .await?;

    // 3. At most one active OWNER membership per workspace.
    tx.query(
        r#"
        CREATE UNIQUE INDEX workspace_members_one_active_owner
        ON public.workspace_members (workspace_id)
        WHERE role = 'OWNER' AND deleted_at IS NULL
        "#,
    )
    .statement()
    .await?;

    // 4. Serialize all membership changes by locking the parent workspace.
    // Membership identity columns are immutable.
    tx.query(
        r#"
        CREATE FUNCTION private.lock_workspace_membership_parent()
        RETURNS trigger
        LANGUAGE plpgsql
        SECURITY INVOKER
        SET search_path = pg_catalog
        AS $function$
        DECLARE
            target_workspace_id bigint;
        BEGIN
            IF TG_OP = 'DELETE' THEN
                target_workspace_id := OLD.workspace_id;
            ELSE
                IF TG_OP = 'UPDATE'
                   AND (
                       OLD.workspace_id IS DISTINCT FROM NEW.workspace_id
                       OR OLD.user_id IS DISTINCT FROM NEW.user_id
                   )
                THEN
                    RAISE EXCEPTION
                        'workspace_members identity columns cannot be changed'
                        USING
                            ERRCODE = '23514',
                            CONSTRAINT = 'workspace_members_identity_immutable';
                END IF;

                target_workspace_id := NEW.workspace_id;
            END IF;

            PERFORM 1
            FROM public.workspaces AS w
            WHERE w.id = target_workspace_id
            FOR UPDATE;

            IF TG_OP = 'DELETE' THEN
                RETURN OLD;
            END IF;

            RETURN NEW;
        END;
        $function$
        "#,
    )
    .statement()
    .await?;

    // 5. Validate the final owner state at transaction commit.
    tx.query(
        r#"
        CREATE FUNCTION private.enforce_workspace_owner_membership()
        RETURNS trigger
        LANGUAGE plpgsql
        SECURITY INVOKER
        SET search_path = pg_catalog
        AS $function$
        DECLARE
            target_workspace_id bigint;
            expected_owner_id bigint;
            active_owner_count bigint;
            matching_owner_count bigint;
        BEGIN
            IF TG_TABLE_NAME = 'workspaces' THEN
                IF TG_OP = 'DELETE' THEN
                    target_workspace_id := OLD.id;
                ELSE
                    target_workspace_id := NEW.id;
                END IF;
            ELSE
                IF TG_OP = 'DELETE' THEN
                    target_workspace_id := OLD.workspace_id;
                ELSE
                    target_workspace_id := NEW.workspace_id;
                END IF;
            END IF;

            SELECT w.owner_id
            INTO expected_owner_id
            FROM public.workspaces AS w
            WHERE w.id = target_workspace_id
            FOR UPDATE;

            -- A physically deleted workspace has no remaining invariant.
            IF NOT FOUND THEN
                RETURN NULL;
            END IF;

            SELECT
                count(*),
                count(*) FILTER (
                    WHERE wm.user_id = expected_owner_id
                )
            INTO
                active_owner_count,
                matching_owner_count
            FROM public.workspace_members AS wm
            WHERE wm.workspace_id = target_workspace_id
              AND wm.role = 'OWNER'
              AND wm.deleted_at IS NULL;

            IF active_owner_count <> 1 OR matching_owner_count <> 1 THEN
                RAISE EXCEPTION
                    'Workspace % must have exactly one active OWNER membership matching owner_id %',
                    target_workspace_id,
                    expected_owner_id
                    USING
                        ERRCODE = '23514',
                        CONSTRAINT = 'workspace_owner_membership_consistency';
            END IF;

            RETURN NULL;
        END;
        $function$
        "#,
    )
    .statement()
    .await?;

    // 6. Lock the workspace before any membership row is changed.
    tx.query(
        r#"
        CREATE TRIGGER workspace_members_lock_parent
        BEFORE INSERT OR UPDATE OR DELETE
        ON public.workspace_members
        FOR EACH ROW
        EXECUTE FUNCTION private.lock_workspace_membership_parent()
        "#,
    )
    .statement()
    .await?;

    // 7. Validate owner consistency at transaction commit.
    tx.query(
        r#"
        CREATE CONSTRAINT TRIGGER workspaces_owner_membership_consistency
        AFTER INSERT OR UPDATE OR DELETE
        ON public.workspaces
        DEFERRABLE INITIALLY DEFERRED
        FOR EACH ROW
        EXECUTE FUNCTION private.enforce_workspace_owner_membership()
        "#,
    )
    .statement()
    .await?;

    tx.query(
        r#"
        CREATE CONSTRAINT TRIGGER workspace_members_owner_membership_consistency
        AFTER INSERT OR UPDATE OR DELETE
        ON public.workspace_members
        DEFERRABLE INITIALLY DEFERRED
        FOR EACH ROW
        EXECUTE FUNCTION private.enforce_workspace_owner_membership()
        "#,
    )
    .statement()
    .await?;

    // Trigger functions are internal database implementation details.
    tx.query(
        r#"
        REVOKE ALL ON FUNCTION
            private.lock_workspace_membership_parent()
        FROM PUBLIC
        "#,
    )
    .statement()
    .await?;

    tx.query(
        r#"
        REVOKE ALL ON FUNCTION
            private.enforce_workspace_owner_membership()
        FROM PUBLIC
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
