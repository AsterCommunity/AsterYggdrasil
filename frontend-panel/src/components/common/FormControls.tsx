import { isValidElement, type ReactNode } from "react";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Textarea } from "@/components/ui/textarea";
import {
	textControlClasses,
	textControlFocusClasses,
} from "@/components/ui/textControlStyles";
import { cn } from "@/lib/utils";

export function Field({
	children,
	className,
	description,
	descriptionId,
	error,
	errorId,
	htmlFor,
	label,
	required,
}: {
	children: ReactNode;
	className?: string;
	description?: string;
	descriptionId?: string;
	error?: string;
	errorId?: string;
	htmlFor?: string;
	label: string;
	required?: boolean;
}) {
	const controlId =
		htmlFor ??
		(isValidElement<{ id?: unknown }>(children) &&
		typeof children.props.id === "string"
			? children.props.id
			: undefined);
	return (
		<div className={cn("grid gap-2", className)}>
			<Label htmlFor={controlId}>
				{label}
				{required ? <span className="text-destructive"> *</span> : null}
			</Label>
			{children}
			{description ? (
				<p
					id={descriptionId}
					className="text-muted-foreground text-xs leading-5"
				>
					{description}
				</p>
			) : null}
			{error ? (
				<p id={errorId} className="text-destructive text-sm font-medium">
					{error}
				</p>
			) : null}
		</div>
	);
}

export function TextField({
	label,
	value,
	onChange,
	type = "text",
	placeholder,
	required,
	className,
}: {
	label: string;
	value: string;
	onChange: (value: string) => void;
	type?: string;
	placeholder?: string;
	required?: boolean;
	className?: string;
}) {
	const id = label.toLowerCase().replaceAll(/\W+/g, "-");
	return (
		<Field label={label} htmlFor={id} className={className}>
			<Input
				id={id}
				type={type}
				value={value}
				placeholder={placeholder}
				required={required}
				onChange={(event) => onChange(event.currentTarget.value)}
			/>
		</Field>
	);
}

export function TextareaField({
	label,
	value,
	onChange,
	placeholder,
	className,
	rows,
}: {
	label: string;
	value: string;
	onChange: (value: string) => void;
	placeholder?: string;
	className?: string;
	rows?: number;
}) {
	const id = label.toLowerCase().replaceAll(/\W+/g, "-");
	return (
		<Field label={label} htmlFor={id} className={className}>
			<Textarea
				id={id}
				value={value}
				placeholder={placeholder}
				rows={rows}
				onChange={(event) => onChange(event.currentTarget.value)}
			/>
		</Field>
	);
}

export function NativeSelectField({
	label,
	value,
	onChange,
	options,
	className,
}: {
	label: string;
	value: string;
	onChange: (value: string) => void;
	options: { label: string; value: string }[];
	className?: string;
}) {
	const id = label.toLowerCase().replaceAll(/\W+/g, "-");
	return (
		<Field label={label} htmlFor={id} className={className}>
			<select
				id={id}
				value={value}
				onChange={(event) => onChange(event.currentTarget.value)}
				className={cn(
					"h-8 px-2.5 text-sm",
					textControlClasses,
					textControlFocusClasses,
				)}
			>
				{options.map((option) => (
					<option key={option.value} value={option.value}>
						{option.label}
					</option>
				))}
			</select>
		</Field>
	);
}
