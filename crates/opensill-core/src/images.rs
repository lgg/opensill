//! Local image processing, independent of the desktop shell.
use image::{DynamicImage, ImageFormat, GenericImageView, ImageReader, Limits};
use std::{io::{Cursor,Write},path::Path};
const MAX_PIXELS:u64=40_000_000;
pub fn load(path:&Path)->Result<DynamicImage,String>{
    if std::fs::metadata(path).map_err(|e|e.to_string())?.len()>100*1024*1024{return Err("Image exceeds 100 MB".into());}
    let mut reader=ImageReader::open(path).map_err(|e|e.to_string())?.with_guessed_format().map_err(|e|e.to_string())?;
    let mut limits=Limits::default();limits.max_image_width=Some(16000);limits.max_image_height=Some(16000);limits.max_alloc=Some(256*1024*1024);
    reader.limits(limits);
    let img=reader.decode().map_err(|e|e.to_string())?;
    if u64::from(img.width())*u64::from(img.height())>MAX_PIXELS{return Err("Image exceeds pixel limit".into());}
    Ok(img)
}
pub fn resize(img:DynamicImage,max_width:u32,max_height:u32)->Result<DynamicImage,String>{
    if !(1..=16000).contains(&max_width)||!(1..=16000).contains(&max_height)||u64::from(max_width)*u64::from(max_height)>MAX_PIXELS{return Err("Invalid output size".into());}
    if img.width()<=max_width&&img.height()<=max_height{return Ok(img);}
    Ok(img.resize(max_width,max_height,image::imageops::FilterType::Lanczos3))
}
pub fn encode(img:&DynamicImage,format:&str,quality:u8)->Result<Vec<u8>,String>{
    if !(1..=100).contains(&quality){return Err("Quality must be 1–100".into());}
    let mut bytes=Cursor::new(Vec::new());
    match format{
        "jpg"=>image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes,quality).encode_image(&img.to_rgb8()).map_err(|e|e.to_string())?,
        "png"=>img.write_to(&mut bytes,ImageFormat::Png).map_err(|e|e.to_string())?,
        "webp"=>img.write_to(&mut bytes,ImageFormat::WebP).map_err(|e|e.to_string())?,
        "bmp"=>img.write_to(&mut bytes,ImageFormat::Bmp).map_err(|e|e.to_string())?,
        _=>return Err("Unsupported format".into()),
    }
    Ok(bytes.into_inner())
}
/// Single-page-per-image PDF, with JPEG streams and an explicit cross-reference table.
/// Uses bounded page sizes and writes no source filenames or metadata.
pub fn pdf(images:&[DynamicImage],quality:u8)->Result<Vec<u8>,String>{
    if images.is_empty()||images.len()>20{return Err("Choose 1–20 images".into());}
    let mut out=b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets=vec![0usize];
    fn object(out:&mut Vec<u8>,offsets:&mut Vec<usize>,id:usize,body:&[u8])->Result<(),String>{
        if id!=offsets.len(){return Err("PDF object order".into());}
        offsets.push(out.len());
        write!(out,"{id} 0 obj\n").map_err(|e|e.to_string())?;
        out.extend_from_slice(body);out.extend_from_slice(b"\nendobj\n");Ok(())
    }
    object(&mut out,&mut offsets,1,b"<< /Type /Catalog /Pages 2 0 R >>")?;
    let kids=(0..images.len()).map(|i|format!("{} 0 R",3+i*3)).collect::<Vec<_>>().join(" ");
    object(&mut out,&mut offsets,2,format!("<< /Type /Pages /Count {} /Kids [{kids}] >>",images.len()).as_bytes())?;
    for(i,img)in images.iter().enumerate(){
        let id=3+i*3;let(w,h)=img.dimensions();
        let scale=(595.0/f64::from(w)).min(842.0/f64::from(h)).min(1.0);
        let(pw,ph)=(f64::from(w)*scale,f64::from(h)*scale);
        let page=format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.3} {ph:.3}] /Resources << /XObject << /Im0 {} 0 R >> >> /Contents {} 0 R >>",id+1,id+2);
        object(&mut out,&mut offsets,id,page.as_bytes())?;
        let jpeg=encode(img,"jpg",quality)?;
        let mut stream=format!("<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",jpeg.len()).into_bytes();
        stream.extend(jpeg);stream.extend_from_slice(b"\nendstream");
        object(&mut out,&mut offsets,id+1,&stream)?;
        let content=format!("q {pw:.3} 0 0 {ph:.3} 0 0 cm /Im0 Do Q\n");
        let stream=format!("<< /Length {} >>\nstream\n{content}endstream",content.len());
        object(&mut out,&mut offsets,id+2,stream.as_bytes())?;
        if out.len()>128*1024*1024{return Err("PDF exceeds output limit".into());}
    }
    let xref=out.len();
    write!(out,"xref\n0 {}\n0000000000 65535 f \n",offsets.len()).map_err(|e|e.to_string())?;
    for offset in &offsets[1..]{writeln!(out,"{offset:010} 00000 n ").map_err(|e|e.to_string())?;}
    write!(out,"trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",offsets.len()).map_err(|e|e.to_string())?;
    Ok(out)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn resize_preserves_aspect(){let i=DynamicImage::new_rgb8(100,50);let r=resize(i,20,20).unwrap();assert_eq!(r.dimensions(),(20,10));}
    #[test]fn codec_roundtrip(){let i=DynamicImage::new_rgb8(16,8);for f in ["jpg","png","webp","bmp"]{let b=encode(&i,f,80).unwrap();assert_eq!(image::load_from_memory(&b).unwrap().dimensions(),(16,8));}assert!(encode(&i,"exe",80).is_err());}
    #[test]fn pdf_cross_reference(){let b=pdf(&[DynamicImage::new_rgb8(20,10)],80).unwrap();assert!(b.starts_with(b"%PDF-1.4"));let s=String::from_utf8_lossy(&b);assert!(s.contains("/Count 1"));assert!(s.ends_with("%%EOF\n"));}
}
