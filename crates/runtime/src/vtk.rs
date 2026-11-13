//! Writes ParaView collections and their serial VTK snapshots.

use crate::results::Frame;
use anyhow::{Context, Result};
use somasim_core::ScalarField;
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};
use vtkio::model::{
    Attribute, Attributes, ByteOrder, DataSet, IOBuffer, PolyDataPiece, Version, VertexNumbers, Vtk,
};

// vtkio handles the snapshots; ParaView's Collection is a separate file type.
pub(crate) struct Series(BufWriter<File>);

impl Series {
    pub(crate) fn create(path: &Path) -> Result<Self> {
        let mut file = BufWriter::new(File::create(path)?);
        writeln!(
            file,
            r#"<?xml version="1.0"?>
<VTKFile type="Collection" version="0.1" byte_order="LittleEndian">
  <Collection>"#
        )?;
        Ok(Self(file))
    }

    pub(crate) fn frame(&mut self, time: f64, name: &str) -> Result<()> {
        writeln!(
            self.0,
            r#"    <DataSet timestep="{time}" group="" part="0" file="{name}"/>"#
        )?;
        Ok(())
    }

    pub(crate) fn finish(mut self) -> Result<()> {
        writeln!(self.0, "  </Collection>\n</VTKFile>")?;
        self.0.flush()?;
        Ok(())
    }
}

pub(crate) fn write_cells(path: &Path, frame: &Frame) -> Result<()> {
    let count = frame.cells.len() as u64;
    let mut positions = Vec::with_capacity(frame.cells.len() * 3);
    let mut ids = Vec::with_capacity(frame.cells.len());
    let mut diameters = Vec::with_capacity(frame.cells.len());
    let mut populations = Vec::with_capacity(frame.cells.len());
    let mut arrested = Vec::with_capacity(frame.cells.len());
    for cell in &frame.cells {
        positions.extend(cell.position_um);
        ids.push(i64::try_from(cell.id.context("missing Rust cell ID")?)?);
        diameters.push(cell.diameter_um);
        populations.push(u32::try_from(cell.population)?);
        arrested.push(u8::from(cell.arrested));
    }
    let data = DataSet::inline(PolyDataPiece {
        points: IOBuffer::F64(positions),
        verts: Some(VertexNumbers::XML {
            connectivity: (0..count).collect(),
            offsets: (1..=count).collect(),
        }),
        data: Attributes {
            point: vec![
                Attribute::generic("cell_id", 1).with_data(ids),
                Attribute::generic("diameter_um", 1).with_data(diameters),
                Attribute::generic("population", 1).with_data(populations),
                Attribute::generic("arrested", 1).with_data(arrested),
            ],
            ..Default::default()
        },
        ..Default::default()
    });
    let xml = vtk_xml(data)?;

    // vtkio's XML model omits field data, the global ID role, and the point array name.
    let (header, piece) = xml
        .split_once("<PolyData>")
        .context("missing vtkio PolyData tag")?;
    let (piece_start, point_data) = piece
        .split_once("<PointData>")
        .context("missing vtkio PointData tag")?;
    let (arrays, points) = point_data
        .split_once("<Points><DataArray ")
        .context("missing vtkio Points array")?;
    let mut file = BufWriter::new(File::create(path)?);
    write!(
        file,
        r#"{header}<PolyData><FieldData><DataArray type="Float64" Name="TimeValue" NumberOfTuples="1" format="ascii">{}</DataArray></FieldData>{piece_start}<PointData GlobalIds="cell_id">{arrays}<Points><DataArray Name="position_um" {points}"#,
        frame.time_min
    )?;
    file.flush()?;
    Ok(())
}

pub(crate) fn write_field(path: &Path, grid: &ScalarField, scalar: &str) -> Result<()> {
    // Keep f64 geometry and stream base64 to avoid vtkio's full-document XML buffers.
    let (origin, spacing, resolution) = grid.geometry();
    let last = resolution - 1;
    let extent = format!("0 {last} 0 {last} 0 {last}");
    let bytes = IOBuffer::F64(grid.values().to_vec()).into_bytes_with_size(
        ByteOrder::LittleEndian,
        vtkio::xml::Compressor::None,
        0,
    );
    let mut file = BufWriter::new(File::create(path)?);
    write!(
        file,
        r#"<VTKFile type="ImageData" version="1.0" byte_order="LittleEndian" header_type="UInt64">
<ImageData WholeExtent="{extent}" Origin="{origin} {origin} {origin}" Spacing="{spacing} {spacing} {spacing}">
<Piece Extent="{extent}"><PointData Scalars="{scalar}"><DataArray type="Float64" Name="{scalar}" format="binary">"#
    )?;
    let mut encoder = base64::write::EncoderWriter::new(&mut file, base64::STANDARD);
    encoder.write_all(&bytes)?;
    let file = encoder.finish()?;
    writeln!(
        file,
        "</DataArray></PointData></Piece></ImageData></VTKFile>"
    )?;
    file.flush()?;
    Ok(())
}

fn vtk_xml(data: DataSet) -> Result<String> {
    let mut xml = Vec::new();
    Vtk {
        version: Version::new((1, 0)),
        title: String::new(),
        byte_order: ByteOrder::LittleEndian,
        data,
        file_path: None,
    }
    .write_xml(&mut xml)?;
    Ok(String::from_utf8(xml)?)
}
