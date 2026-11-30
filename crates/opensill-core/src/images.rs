//! Local image processing, independent of the desktop shell.
use image::{DynamicImage, ImageFormat, GenericImageView, ImageReader, ImageDecoder, Limits};
use std::{io::{Cursor,Write},path::Path};
const MAX_PIXELS:u64=40_000_000;
pub fn load(path:&Path)->Result<DynamicImage,String>{
    let file=std::fs::File::open(path).map_err(|e|e.to_string())?;
    if file.metadata().map_err(|e|e.to_string())?.len()>100*1024*1024{return Err("Image exceeds 100 MB".into());}
    let mut reader=ImageReader::new(std::io::BufReader::new(file)).with_guessed_format().map_err(|e|e.to_string())?;
    let mut limits=Limits::default();limits.max_image_width=Some(16000);limits.max_image_height=Some(16000);limits.max_alloc=Some(256*1024*1024);
    reader.limits(limits);
    let mut decoder=reader.into_decoder().map_err(|e|e.to_string())?;
    let (w,h)=decoder.dimensions();
    if w==0||h==0||u64::from(w)*u64::from(h)>MAX_PIXELS||decoder.total_bytes()>256*1024*1024{return Err("Image exceeds decoded size limit".into());}
    let orientation=decoder.orientation().ok();
    let mut img=DynamicImage::from_decoder(decoder).map_err(|e|e.to_string())?;
    if let Some(orientation)=orientation{img.apply_orientation(orientation);}
    Ok(img)
}
pub fn validate_resize(max_width:u32,max_height:u32)->Result<(),String>{
    if !(1..=16000).contains(&max_width)||!(1..=16000).contains(&max_height)||u64::from(max_width)*u64::from(max_height)>MAX_PIXELS{return Err("Invalid output size".into());}
    Ok(())
}
pub fn resize(img:DynamicImage,max_width:u32,max_height:u32)->Result<DynamicImage,String>{
    validate_resize(max_width,max_height)?;
    if img.width()<=max_width&&img.height()<=max_height{return Ok(img);}
    Ok(img.resize(max_width,max_height,image::imageops::FilterType::Lanczos3))
}
/// Flatten alpha explicitly for formats with no transparency.
fn opaque_rgb(img:&DynamicImage)->image::RgbImage{
    if !img.color().has_alpha(){return img.to_rgb8();}
    let rgba=img.to_rgba8();
    image::RgbImage::from_fn(rgba.width(),rgba.height(),|x,y|{
        let p=rgba.get_pixel(x,y).0;let a=u32::from(p[3]);
        image::Rgb([0,1,2].map(|i|((u32::from(p[i])*a+255*(255-a)+127)/255) as u8))
    })
}
pub fn encode(img:&DynamicImage,format:&str,quality:u8)->Result<Vec<u8>,String>{
    if !(1..=100).contains(&quality){return Err("Quality must be 1–100".into());}
    let mut bytes=Cursor::new(Vec::new());
    match format{
        "jpg"=>image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes,quality).encode_image(&opaque_rgb(img)).map_err(|e|e.to_string())?,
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
    pdf_iter(images.len(),images.iter().map(Ok::<_,String>),quality)
}
/// Consume pages incrementally so a batch need not retain all decoded images.
pub fn pdf_iter<T:std::borrow::Borrow<DynamicImage>>(count:usize,images:impl IntoIterator<Item=Result<T,String>>,quality:u8)->Result<Vec<u8>,String>{
    if !(1..=20).contains(&count){return Err("Choose 1–20 images".into());}
    if !(1..=100).contains(&quality){return Err("Invalid PDF quality".into());}
    let mut out=b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets=vec![0usize];
    fn object(out:&mut Vec<u8>,offsets:&mut Vec<usize>,id:usize,body:&[u8])->Result<(),String>{
        if id!=offsets.len(){return Err("PDF object order".into());}
        offsets.push(out.len());
        write!(out,"{id} 0 obj\n").map_err(|e|e.to_string())?;
        out.extend_from_slice(body);out.extend_from_slice(b"\nendobj\n");Ok(())
    }
    object(&mut out,&mut offsets,1,b"<< /Type /Catalog /Pages 2 0 R >>")?;
    let kids=(0..count).map(|i|format!("{} 0 R",3+i*3)).collect::<Vec<_>>().join(" ");
    object(&mut out,&mut offsets,2,format!("<< /Type /Pages /Count {count} /Kids [{kids}] >>").as_bytes())?;
    let mut pages=images.into_iter();let mut pixels=0u64;
    for i in 0..count{
        let owned=pages.next().ok_or("Missing PDF page")??;
        let img=owned.borrow();
        let id=3+i*3;let(w,h)=img.dimensions();
        pixels=pixels.checked_add(u64::from(w)*u64::from(h)).ok_or("PDF dimensions overflow")?;
        if w==0||h==0||pixels>MAX_PIXELS{return Err("Invalid PDF image dimensions or total pixel limit".into());}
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
    if pages.next().is_some(){return Err("Unexpected extra PDF page".into());}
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

#[cfg(test)]
mod audit_tests{
    use super::*;
    #[test]fn transparent_pixels_flatten_to_white(){
        let img=DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(1,1,image::Rgba([1,2,3,0])));
        assert_eq!(opaque_rgb(&img).get_pixel(0,0).0,[255,255,255]);
        let img=DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(1,1,image::Rgba([255,0,0,128])));
        assert_eq!(opaque_rgb(&img).get_pixel(0,0).0,[255,127,127]);
    }
    #[test]fn invalid_bounds_are_rejected(){
        assert!(validate_resize(0,100).is_err());assert!(validate_resize(16000,16000).is_err());
        assert!(pdf(&[DynamicImage::new_rgb8(0,1)],80).is_err());
    }
}

#[cfg(test)]
mod streamed_pdf_tests{
    use super::*;
    #[test]fn validates_page_count_and_propagates_decode_errors(){
        let page=||Ok(DynamicImage::new_rgb8(10,10));
        assert!(pdf_iter(2,[page()],80).is_err());
        assert!(pdf_iter(1,[page(),page()],80).is_err());
        assert_eq!(pdf_iter(2,[page(),Err("decode failed".into())],80).unwrap_err(),"decode failed");
        let out=pdf_iter(2,[page(),page()],80).unwrap();
        assert!(String::from_utf8_lossy(&out).contains("/Count 2"));
    }
}
