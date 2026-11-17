import { FEATURE_FLAGS } from "@organon/shared/constants";
import { env } from "renderer/env.renderer";
import { useIsOrganizationAdmin } from "renderer/hooks/useIsOrganizationAdmin";
import { useFeatureFlagEnabled } from "renderer/lib/feature-flags";

export function usePluginsSettingsVisible(): boolean {
	const pluginsFlag = useFeatureFlagEnabled(FEATURE_FLAGS.PLUGINS);
	const isAdmin = useIsOrganizationAdmin() === true;
	return (env.NODE_ENV === "development" || pluginsFlag === true) && isAdmin;
}
