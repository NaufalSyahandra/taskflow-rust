
use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // 1. Protect PERSONAL workspaces from archive, deletion,
    // ownership transfer, and type changes.
    tx.query(
        r#"
        CREATE FUNCTION private.guard_personal_workspace()
        RETURNS trigger
        LANGUAGE plpgsql
        SECURITY INVOKER
        SET search_path = pg_catalog
        AS $function$
        BEGIN
            IF TG_OP = 'DELETE' THEN
                IF OLD.type = 'PERSONAL' THEN
                    RAISE EXCEPTION
                        'Personal workspaces cannot be physically deleted'
                        USING
                            ERRCODE = '23514',
                            CONSTRAINT = 'personal_workspace_protected';
                END IF;

                RETURN OLD;
            END IF;

            IF TG_OP = 'INSERT' THEN
                IF NEW.type = 'PERSONAL'
                   AND (
                       NEW.archived_at IS NOT NULL
                       OR NEW.deleted_at IS NOT NULL
                   )
                THEN
                    RAISE EXCEPTION
                        'Personal workspaces cannot be created archived or deleted'
                        USING
                            ERRCODE = '23514',
                            CONSTRAINT = 'personal_workspace_protected';
                END IF;

                RETURN NEW;
            END IF;

            -- Workspace type is immutable for both PERSONAL and TEAM.
            IF OLD.type IS DISTINCT FROM NEW.type THEN
                RAISE EXCEPTION
                    'Workspace type cannot be changed'
                    USING
                        ERRCODE = '23514',
                        CONSTRAINT = 'workspace_type_immutable';
            END IF;

            IF OLD.type = 'PERSONAL' THEN
                IF NEW.owner_id IS DISTINCT FROM OLD.owner_id THEN
                    RAISE EXCEPTION
                        'Personal workspace ownership cannot be transferred'
                        USING
                            ERRCODE = '23514',
                            CONSTRAINT = 'personal_workspace_protected';
                END IF;

                IF NEW.archived_at IS DISTINCT FROM OLD.archived_at
                   OR NEW.deleted_at IS DISTINCT FROM OLD.deleted_at
                THEN
                    RAISE EXCEPTION
                        'Personal workspaces cannot be archived or deleted'
                        USING
                            ERRCODE = '23514',
                            CONSTRAINT = 'personal_workspace_protected';
                END IF;
            END IF;

            RETURN NEW;
        END;
        $function$
        "#,
    )
    .statement()
    .await?;

    // 2. Extend the existing membership parent-lock trigger function.
    // Preserve serialization and identity immutability, while enforcing
    // PERSONAL workspace membership restrictions.
    tx.query(
        r#"
        CREATE OR REPLACE FUNCTION private.lock_workspace_membership_parent()
        RETURNS trigger
        LANGUAGE plpgsql
        SECURITY INVOKER
        SET search_path = pg_catalog
        AS $function$
        DECLARE
            target_workspace_id bigint;
            parent_workspace_type text;
            expected_owner_id bigint;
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

            -- Serialize changes against the parent workspace.
            SELECT w.type, w.owner_id
            INTO parent_workspace_type, expected_owner_id
            FROM public.workspaces AS w
            WHERE w.id = target_workspace_id
            FOR UPDATE;

            IF FOUND AND parent_workspace_type = 'PERSONAL' THEN
                -- PERSONAL workspace membership cannot be removed.
                IF TG_OP = 'DELETE' THEN
                    RAISE EXCEPTION
                        'Personal workspace owner membership cannot be deleted'
                        USING
                            ERRCODE = '23514',
                            CONSTRAINT = 'personal_workspace_membership_restricted';
                END IF;

                -- Only its active OWNER membership is permitted.
                IF NEW.user_id IS DISTINCT FROM expected_owner_id
                   OR NEW.role IS DISTINCT FROM 'OWNER'
                   OR NEW.deleted_at IS NOT NULL
                THEN
                    RAISE EXCEPTION
                        'Personal workspaces cannot have invited, non-owner, or deleted memberships'
                        USING
                            ERRCODE = '23514',
                            CONSTRAINT = 'personal_workspace_membership_restricted';
                END IF;
            END IF;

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

    // 3. Install the PERSONAL workspace protection trigger.
    tx.query(
        r#"
        CREATE TRIGGER workspaces_guard_personal_workspace
        BEFORE INSERT OR UPDATE OR DELETE
        ON public.workspaces
        FOR EACH ROW
        EXECUTE FUNCTION private.guard_personal_workspace()
        "#,
    )
    .statement()
    .await?;

    // 4. Keep internal trigger functions unavailable for direct
    // invocation by PUBLIC.
    tx.query(
        r#"
        REVOKE ALL ON FUNCTION
            private.guard_personal_workspace()
        FROM PUBLIC
        "#,
    )
    .statement()
    .await?;

    tx.query(
        r#"
        REVOKE ALL ON FUNCTION
            private.lock_workspace_membership_parent()
        FROM PUBLIC
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
