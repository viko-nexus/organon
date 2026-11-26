/**
 * Organon has one local member, and its local API answers invitations with
 * 404 (`main/lib/local-api/server.ts`), so no screen offers "Invite member".
 */
export function useInviteMember(): (() => void) | undefined {
	return undefined;
}
