export function replySubject(subject: string): string {
	return /^re:/i.test(subject.trim()) ? subject : `Re: ${subject}`;
}

export function forwardSubject(subject: string): string {
	return /^(fwd?|fw):/i.test(subject.trim()) ? subject : `Fwd: ${subject}`;
}

export function quoteBody(original: string, header: string): string {
	const quoted = original
		.replace(/\r\n/g, "\n")
		.split("\n")
		.map((line) => `> ${line}`)
		.join("\n");
	return `\n\n${header}\n${quoted}`;
}

export function replyAllRecipients(input: {
	me: string;
	from: string[];
	to: string[];
	cc: string[];
}): { to: string[]; cc: string[] } {
	const me = input.me.toLowerCase();
	const seen = new Set<string>([me]);
	const take = (addresses: string[]) =>
		addresses.filter((address) => {
			const key = address.toLowerCase();
			if (seen.has(key)) return false;
			seen.add(key);
			return true;
		});
	const to = take([...input.from, ...input.to]);
	const cc = take(input.cc);
	return { to, cc };
}
