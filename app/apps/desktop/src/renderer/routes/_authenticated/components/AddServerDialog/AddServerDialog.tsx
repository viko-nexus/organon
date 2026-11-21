import { Trans, useLingui } from "@lingui/react/macro";
import { errorMessage } from "@organon/i18n/errors";
import { Button } from "@organon/ui/button";
import {
	Dialog,
	DialogContent,
	DialogDescription,
	DialogFooter,
	DialogHeader,
	DialogTitle,
} from "@organon/ui/dialog";
import { Input } from "@organon/ui/input";
import { Label } from "@organon/ui/label";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@organon/ui/select";
import { useEffect, useState } from "react";
import { electronTrpc } from "renderer/lib/electron-trpc";
import {
	type NewServer,
	type NewServerProblem,
	newServerProblems,
} from "shared/servers";

const DEFAULT_KEY = "default";

function useProblemText(): Record<NewServerProblem, string> {
	const { t } = useLingui();
	return {
		alias_invalid: t({
			message: "Use letters, digits, dot, dash or underscore, without spaces.",
		}),
		alias_taken: t({ message: "Your SSH config already has this name." }),
		host_invalid: t({ message: "Enter an IP address or a domain name." }),
		user_invalid: t({ message: "Not a valid Linux user name." }),
		port_invalid: t({ message: "A port is a number from 1 to 65535." }),
		key_invalid: t({ message: "This key is not in ~/.ssh." }),
	};
}

/**
 * Adds a server to ~/.ssh/config.d/organon, which ~/.ssh/config includes.
 * Organon asks for no password here; the key is installed from the server's page.
 */
export function AddServerDialog({
	open,
	onOpenChange,
	onAdded,
}: {
	open: boolean;
	onOpenChange: (open: boolean) => void;
	onAdded?: (alias: string) => void;
}) {
	const { t } = useLingui();
	const utils = electronTrpc.useUtils();
	const problemText = useProblemText();
	const { data: hosts } = electronTrpc.servers.list.useQuery(undefined, {
		enabled: open,
	});
	const { data: keys } = electronTrpc.servers.keys.useQuery(undefined, {
		enabled: open,
	});
	const [alias, setAlias] = useState("");
	const [hostName, setHostName] = useState("");
	const [user, setUser] = useState("");
	const [port, setPort] = useState("22");
	const [key, setKey] = useState(DEFAULT_KEY);
	const [submitted, setSubmitted] = useState(false);
	const add = electronTrpc.servers.add.useMutation({
		onSuccess: (_result, input) => {
			void utils.servers.list.invalidate();
			void utils.servers.managed.invalidate();
			onOpenChange(false);
			onAdded?.(input.alias);
		},
	});

	const resetAdd = add.reset;
	useEffect(() => {
		if (!open) return;
		setAlias("");
		setHostName("");
		setUser("");
		setPort("22");
		setKey(DEFAULT_KEY);
		setSubmitted(false);
		resetAdd();
	}, [open, resetAdd]);

	const server: NewServer = {
		alias: alias.trim(),
		hostName: hostName.trim(),
		user: user.trim() || undefined,
		port: port.trim() ? Number(port.trim()) : undefined,
		identityFile: key === DEFAULT_KEY ? undefined : key,
	};
	const problems = newServerProblems(server, hosts ?? []);
	const problem = (field: keyof NewServer, typed: string) => {
		const found = problems[field];
		return found && (submitted || typed.trim()) ? problemText[found] : null;
	};
	const refused = add.error?.message as NewServerProblem | undefined;

	const field = (
		id: string,
		label: React.ReactNode,
		value: string,
		onChange: (value: string) => void,
		placeholder: string,
		error: string | null,
	) => (
		<div className="flex flex-col gap-1.5">
			<Label htmlFor={id}>{label}</Label>
			<Input
				id={id}
				value={value}
				placeholder={placeholder}
				autoComplete="off"
				spellCheck={false}
				aria-invalid={error ? true : undefined}
				onChange={(event) => onChange(event.target.value)}
			/>
			{error && <p className="text-xs text-destructive">{error}</p>}
		</div>
	);

	return (
		<Dialog open={open} onOpenChange={onOpenChange}>
			<DialogContent className="sm:max-w-md">
				<form
					className="flex flex-col gap-4"
					onSubmit={(event) => {
						event.preventDefault();
						setSubmitted(true);
						if (Object.keys(problems).length > 0) return;
						add.mutate({
							alias: server.alias,
							hostName: server.hostName,
							user: server.user,
							port: server.port,
							identityFile: server.identityFile,
						});
					}}
				>
					<DialogHeader>
						<DialogTitle>
							<Trans>Add server</Trans>
						</DialogTitle>
						<DialogDescription>
							<Trans>
								Organon writes it to ~/.ssh/config.d/organon and includes that
								file at the top of ~/.ssh/config, after a backup. The same name
								then works in any terminal: ssh name.
							</Trans>
						</DialogDescription>
					</DialogHeader>
					{field(
						"server-alias",
						<Trans>Name</Trans>,
						alias,
						setAlias,
						"my-vps",
						problem("alias", alias),
					)}
					{field(
						"server-host",
						<Trans>Address</Trans>,
						hostName,
						setHostName,
						t({ message: "IP address or domain" }),
						problem("hostName", hostName),
					)}
					<div className="grid grid-cols-[1fr_6rem] gap-3">
						{field(
							"server-user",
							<Trans>User</Trans>,
							user,
							setUser,
							"root",
							problem("user", user),
						)}
						{field(
							"server-port",
							<Trans>Port</Trans>,
							port,
							setPort,
							"22",
							problem("port", port),
						)}
					</div>
					<div className="flex flex-col gap-1.5">
						<Label htmlFor="server-key">
							<Trans>Key</Trans>
						</Label>
						<Select value={key} onValueChange={setKey}>
							<SelectTrigger id="server-key">
								<SelectValue />
							</SelectTrigger>
							<SelectContent>
								<SelectItem value={DEFAULT_KEY}>
									<Trans>ssh-agent and the default keys</Trans>
								</SelectItem>
								{(keys ?? []).map((path) => (
									<SelectItem key={path} value={path}>
										<span className="font-mono text-xs">{path}</span>
									</SelectItem>
								))}
							</SelectContent>
						</Select>
					</div>
					{add.error && (
						<p className="text-xs text-destructive">
							{refused && refused in problemText
								? problemText[refused]
								: errorMessage(add.error)}
						</p>
					)}
					<DialogFooter>
						<Button
							type="button"
							variant="ghost"
							onClick={() => onOpenChange(false)}
						>
							<Trans>Cancel</Trans>
						</Button>
						<Button type="submit" disabled={add.isPending}>
							<Trans>Add server</Trans>
						</Button>
					</DialogFooter>
				</form>
			</DialogContent>
		</Dialog>
	);
}
