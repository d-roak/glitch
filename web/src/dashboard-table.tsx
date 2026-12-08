import { flexRender, type RowData } from "@tanstack/react-table"
import { getCoreRowModel, useLegacyTable, type LegacyColumnDef as ColumnDef } from "@tanstack/react-table/legacy"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"

export function DashboardTable<T extends RowData>({ data, columns, empty, openRow }: {
  data: T[]
  columns: ColumnDef<T>[]
  empty: string
  openRow?: (row: T) => void
}) {
  const table = useLegacyTable({ data, columns, getCoreRowModel: getCoreRowModel() })
  const rows = table.getRowModel().rows
  return (
    <Table>
      <TableHeader>
        {table.getHeaderGroups().map(group => (
          <TableRow key={group.id}>
            {group.headers.map(header => (
              <TableHead key={header.id} scope="col" className="text-muted-foreground">
                {flexRender(header.column.columnDef.header, header.getContext())}
              </TableHead>
            ))}
          </TableRow>
        ))}
      </TableHeader>
      <TableBody>
        {rows.map(row => (
          <TableRow key={row.id} className={openRow ? "cursor-pointer" : undefined} onClick={openRow && (event => {
            if (!(event.target instanceof Element) || !event.target.closest("button, a, [tabindex]")) openRow(row.original)
          })}>
            {row.getVisibleCells().map(cell => (
              <TableCell key={cell.id} className="py-2.5">
                {flexRender(cell.column.columnDef.cell, cell.getContext())}
              </TableCell>
            ))}
          </TableRow>
        ))}
        {rows.length === 0 && (
          <TableRow><TableCell colSpan={columns.length} className="py-10 text-center text-muted-foreground">{empty}</TableCell></TableRow>
        )}
      </TableBody>
    </Table>
  )
}
