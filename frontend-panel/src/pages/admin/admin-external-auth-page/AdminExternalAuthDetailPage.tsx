import { Navigate, useParams } from "react-router-dom";
import { adminPaths } from "@/router/routePaths";
import { ExternalAuthProviderEditor } from "./ExternalAuthProviderEditor";

function parseProviderId(value: string | undefined) {
	if (!value) return null;
	const id = Number(value);
	if (!Number.isSafeInteger(id) || id <= 0) return null;
	return id;
}

export default function AdminExternalAuthDetailPage() {
	const { providerId } = useParams<{ providerId?: string }>();
	const id = parseProviderId(providerId);
	if (id == null) {
		return <Navigate to={adminPaths.externalAuth} replace />;
	}
	return <ExternalAuthProviderEditor mode="edit" providerId={id} />;
}
