import { render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import RechartsTrendPlot from "./RechartsTrendPlot";
import type { TrendPoint, TrendSeries } from "./trendChartTypes";

type CapturedProps = Record<string, unknown>;

interface CapturedRecharts {
	cartesianGrid?: CapturedProps;
	lineChart?: CapturedProps;
	lines: CapturedProps[];
	responsiveContainer?: CapturedProps;
	tooltip?: CapturedProps;
	xAxis?: CapturedProps;
	yAxis?: CapturedProps;
}

const captured = vi.hoisted<CapturedRecharts>(() => ({ lines: [] }));

vi.mock("recharts", () => ({
	CartesianGrid: (props: CapturedProps) => {
		captured.cartesianGrid = props;
		return null;
	},
	Line: (props: CapturedProps) => {
		captured.lines.push(props);
		return null;
	},
	LineChart: (props: CapturedProps & { children?: ReactNode }) => {
		captured.lineChart = props;
		return <div>{props.children}</div>;
	},
	ResponsiveContainer: (props: CapturedProps & { children?: ReactNode }) => {
		captured.responsiveContainer = props;
		return <div>{props.children}</div>;
	},
	Tooltip: (props: CapturedProps) => {
		captured.tooltip = props;
		return null;
	},
	XAxis: (props: CapturedProps) => {
		captured.xAxis = props;
		return null;
	},
	YAxis: (props: CapturedProps) => {
		captured.yAxis = props;
		return null;
	},
}));

const series: TrendSeries[] = [
	{
		badgeClass: "badge-a",
		key: "active_users",
		label: "Active users",
		stroke: "var(--chart-1)",
		strokeWidth: 2,
	},
	{
		badgeClass: "badge-b",
		key: "active_players",
		label: "Active players",
		stroke: "var(--chart-2)",
		strokeWidth: 1.5,
	},
	{
		badgeClass: "badge-c",
		key: "new_textures",
		label: "New textures",
		stroke: "var(--chart-3)",
		strokeWidth: 2,
	},
	{
		badgeClass: "badge-d",
		key: "yggdrasil_api_calls",
		label: "Yggdrasil API calls",
		stroke: "var(--chart-4)",
		strokeWidth: 2,
	},
];

const point: TrendPoint = {
	active_players: 12,
	active_users: 1234,
	date: "2026-06-15",
	label: "6/15",
	new_textures: 3,
	total_activity: 1249,
	yggdrasil_api_calls: 1_000_000,
};

function renderPlot() {
	return render(<RechartsTrendPlot series={series} trendData={[point]} />);
}

function tooltipContent() {
	const content = captured.tooltip?.content;
	if (typeof content !== "function") {
		throw new Error("Tooltip content callback was not captured");
	}
	return content as (props: Record<string, unknown>) => ReactNode;
}

describe("RechartsTrendPlot", () => {
	beforeEach(() => {
		captured.cartesianGrid = undefined;
		captured.lineChart = undefined;
		captured.lines = [];
		captured.responsiveContainer = undefined;
		captured.tooltip = undefined;
		captured.xAxis = undefined;
		captured.yAxis = undefined;
	});

	it("passes the chart layout and one line per trend series to recharts", () => {
		renderPlot();

		expect(captured.responsiveContainer).toMatchObject({
			debounce: 120,
			height: "100%",
			width: "100%",
		});
		expect(captured.lineChart).toMatchObject({
			data: [point],
			margin: { bottom: 0, left: 0, right: 8, top: 8 },
		});
		expect(captured.cartesianGrid).toMatchObject({
			stroke: "var(--border)",
			strokeDasharray: "4 6",
			vertical: false,
		});
		expect(captured.xAxis).toMatchObject({
			axisLine: false,
			dataKey: "label",
			interval: 0,
			minTickGap: 0,
			padding: { left: 12, right: 12 },
			tick: { fill: "var(--muted-foreground)", fontSize: 12 },
			tickLine: false,
			tickMargin: 12,
		});
		expect(captured.yAxis).toMatchObject({
			allowDecimals: false,
			axisLine: false,
			tick: { fill: "var(--muted-foreground)", fontSize: 12 },
			tickLine: false,
			tickMargin: 8,
			width: 44,
		});
		expect(captured.tooltip).toMatchObject({
			cursor: { stroke: "var(--border)", strokeDasharray: "4 6" },
		});
		expect(captured.lines).toHaveLength(series.length);
		expect(captured.lines[0]).toMatchObject({
			activeDot: {
				fill: "var(--background)",
				r: 4,
				stroke: "var(--chart-1)",
				strokeWidth: 2,
			},
			dataKey: "active_users",
			dot: false,
			isAnimationActive: false,
			name: "Active users",
			stroke: "var(--chart-1)",
			strokeWidth: 2,
			type: "monotone",
		});
		expect(captured.lines.map((line) => line.dataKey)).toEqual([
			"active_users",
			"active_players",
			"new_textures",
			"yggdrasil_api_calls",
		]);
	});

	it("formats the Y-axis tick labels with compact notation", () => {
		renderPlot();

		const tickFormatter = captured.yAxis?.tickFormatter;
		expect(typeof tickFormatter).toBe("function");
		const format = tickFormatter as (value: number) => string;
		const expected = new Intl.NumberFormat(undefined, {
			compactDisplay: "short",
			notation: "compact",
		}).format(1234);

		expect(format(1234)).toBe(expected);
		expect(format(0)).toBe(
			new Intl.NumberFormat(undefined, {
				compactDisplay: "short",
				notation: "compact",
			}).format(0),
		);
	});

	it("renders nothing for inactive, empty, or malformed tooltip payloads", () => {
		renderPlot();
		const content = tooltipContent();

		const inactive = render(
			content({ active: false, payload: [{ payload: point }] }),
		);
		expect(inactive.container).toBeEmptyDOMElement();

		const empty = render(content({ active: true, payload: [] }));
		expect(empty.container).toBeEmptyDOMElement();

		const missing = render(content({ active: true }));
		expect(missing.container).toBeEmptyDOMElement();

		const malformedPayloads: unknown[] = [
			null,
			"not-an-object",
			{ date: "2026-06-15" },
			{ ...point, date: 42 },
			{ ...point, label: null },
			{ ...point, active_users: "1234" },
			{ ...point, active_players: "12" },
			{ ...point, new_textures: "3" },
			{ ...point, yggdrasil_api_calls: "1000000" },
		];
		for (const payload of malformedPayloads) {
			const result = render(content({ active: true, payload: [{ payload }] }));
			expect(result.container).toBeEmptyDOMElement();
		}
	});

	it("renders the tooltip card for a valid trend point", () => {
		renderPlot();
		const content = tooltipContent();

		render(
			content({
				active: true,
				payload: [
					{ payload: null },
					{ dataKey: "active_users", payload: point, value: 1234 },
				],
			}),
		);

		expect(screen.getByText("2026-06-15")).toBeInTheDocument();
		expect(screen.getByText("Active users")).toBeInTheDocument();
		expect(screen.getByText("Active players")).toBeInTheDocument();
		expect(screen.getByText("New textures")).toBeInTheDocument();
		expect(screen.getByText("Yggdrasil API calls")).toBeInTheDocument();
		expect(screen.getByText("1,234")).toBeInTheDocument();
		expect(screen.getByText("12")).toBeInTheDocument();
		expect(screen.getByText("3")).toBeInTheDocument();
		expect(screen.getByText("1,000,000")).toBeInTheDocument();
	});
});
