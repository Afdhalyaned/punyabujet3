"""Creates synthetic bank statements for the test suite. Every name, number and amount is made up."""
import json, os, pikepdf, openpyxl, datetime as dt
from reportlab.pdfgen import canvas
D='tests/statements/'; EXP={}
idn=lambda v:f'{abs(v):,.2f}'.replace(',','_').replace('.',',').replace('_','.')
en=lambda v:f'{abs(v):,.2f}'
class Pdf:
    """Places text by its distance from the top-left corner."""
    def __init__(s,n): s.c=canvas.Canvas(D+n,pagesize=(595,842)); s.y=40; s.c.setFont('Helvetica',8); s.c.setTitle('Synthetic statement')
    def row(s,*cells,dy=14):
        for x,t in cells:
            if x<0: s.c.drawRightString(-x,842-s.y,t)
            else: s.c.drawString(x,842-s.y,t)
        s.y+=dy
        if s.y>790: s.c.showPage(); s.c.setFont('Helvetica',8); s.y=40
    def save(s): s.c.showPage(); s.c.save()
def expect(f,reader,**k): EXP[f]=dict(reader=reader,**k)
HEAD=((40,'Date & Time'),(125,'Source/Destination'),(272,"Transaction Details"),(375,"Notes"),(450,'Amount'),(520,'Balance'))
def jago_rows(p,rows,bal):
    for d,t,src,det,note,a in rows:
        bal=round(bal+a,2); p.row((40,d),(125,src),(272,det),*([(375,note)] if note else []),(-490,('+' if a>0 else '-')+idn(a)),(-560,idn(bal)),dy=10); p.row((40,t),(125,'REF 0001'),dy=20)
    return bal
A=[('01 Dec 2026','08.10','GAJI CV LESTARI','Incoming Transfer','',6500000),('02 Dec 2026','09.15','INDOMARET MELATI','QRIS Payment','',-85500),('03 Dec 2026','12.30','WARUNG BU TINI','QRIS Payment','makan siang',-32000),('05 Dec 2026','07.45','KOPI SENJA','QRIS Payment','',-25000),('05 Dec 2026','07.45','KOPI SENJA','QRIS Payment','',-25000),('08 Dec 2026','19.20','DINDA PRAMESWA BCA 9000000001','Outgoing Transfer','',-1000000)]
B=A+[('15 Dec 2026','10.00','SPP TK PELANGI','Outgoing Transfer','SPP Januari',-1500000),('20 Dec 2026','16.05','APOTEK SEHAT','QRIS Payment','',-64500)]
def jago_pocket(f,rows,end,wrong=0):
    p=Pdf(f); close=1000000+sum(r[5] for r in rows)
    p.row((40,'Pocket Transactions History')); p.row((40,'RAKA PRATAMA')); p.row((40,f'01 Dec 2026 - {end} Dec 2026')); p.row((40,'Main Pocket 100000000001')); p.row((40,'IDR '+idn(close+wrong)),dy=26); p.row(*HEAD,dy=18)
    jago_rows(p,rows,1000000); p.save()
    expect(f,'jago_pocket',status='held' if wrong else 'ready',lines=len(rows),total_in=sum(r[5] for r in rows if r[5]>0),total_out=-sum(r[5] for r in rows if r[5]<0),opening_balance=1000000,closing_balance=close)
jago_pocket('jago_pocket_partial.pdf',A,10); jago_pocket('jago_pocket_full.pdf',B,31); jago_pocket('jago_pocket_wrong_total.pdf',A,10,wrong=1000)
f='jago_monthly_two_pockets.pdf'; p=Pdf(f); p.row((40,'Monthly Statements - December 2026')); p.row((40,'DINDA PRAMESWA / 100000000002'),dy=26); n=i=o=0
for name,pid,opening,rows in (('Main Pocket','100000000003',2000000,[('01 Dec 2026','06.45','GAJI PT NUSANTARA','Incoming Transfer','',7000000),('04 Dec 2026','11.00','Belanja','Pocket Money Out','',-1500000)]),('Belanja','100000000004',50000,[('04 Dec 2026','11.00','Main Pocket','Pocket Money In','',1500000),('06 Dec 2026','15.30','TIP TOP CONTOH','QRIS Payment','beras',-412300)])):
    close=opening+sum(r[5] for r in rows); p.row((40,f'{name} Previous Balance {idn(opening)}')); p.row((40,f'Pocket ID {pid}')); p.row((40,'Total Incoming '+idn(sum(r[5] for r in rows if r[5]>0)))); p.row((40,'Total Outgoing '+idn(sum(r[5] for r in rows if r[5]<0)))); p.row((40,'Closing Balance '+idn(close)),dy=24); p.row(*HEAD,dy=18); jago_rows(p,rows,opening); p.y+=14; n+=len(rows); i+=sum(r[5] for r in rows if r[5]>0); o-=sum(r[5] for r in rows if r[5]<0)
p.save(); expect(f,'jago_monthly',status='ready',lines=n,total_in=i,total_out=o,pockets=2)
def mandiri(f):
    p=Pdf(f); R=[('01 Des 2026','08:00','Transfer dari PT NUSANTARA Remunerasi',12000000),('03 Des 2026','09:30','Pembayaran listrik PLN',-350000),('10 Des 2026','20:15','Transfer ke BANK JAGO RAKA PRATAMA',-6000000),('31 Des 2026','23:59','Biaya administrasi rekening',-12500)]; bal=op=500000; close=op+sum(r[3] for r in R)
    p.row((40,'e-Statement Menara Mandiri')); p.row((40,'Nama/Name : RAKA PRATAMA'),(330,'Periode/Period : 01 Des 2026 - 31 Des 2026')); p.row((40,'Nomor Rekening/Account Number : 1230000001234')); p.row((40,'Saldo Awal/Initial Balance : '+idn(op))); p.row((40,'Dana Masuk/Incoming Transactions : + '+idn(12000000))); p.row((40,'Dana Keluar/Outgoing Transactions : - '+idn(6362500))); p.row((40,'Saldo Akhir/Closing Balance : '+idn(close)),dy=30)
    p.row((30,'No'),(60,'Date'),(180,'Remarks'),(-470,'Amount'),(-560,'Balance'),dy=20)
    for k,(d,t,r,a) in enumerate(R,1): bal+=a; p.row((30,str(k)),(60,d),(180,r),(-470,('+' if a>0 else '-')+idn(a)),(-560,idn(bal)),dy=9); p.row((60,t+' WIB'),dy=22)
    p.save(); return dict(status='ready',lines=4,total_in=12000000,total_out=6362500,opening_balance=op,closing_balance=close)
e=mandiri('mandiri_savings.pdf'); expect('mandiri_savings.pdf','mandiri',**e)
with pikepdf.open(D+'mandiri_savings.pdf') as x: x.save(D+'mandiri_savings_locked.pdf',encryption=pikepdf.Encryption(user='contoh123',owner='contoh123'))
expect('mandiri_savings_locked.pdf','mandiri',**{**e,'status':'locked','password':'contoh123'})
f='mandiri_credit_card.pdf'; p=Pdf(f); R=[('18-Nov-26','19-Nov-26','NETFLIX CONTOH',186000,0),('25-Nov-26','26-Nov-26','TOKO BUKU PELITA',240000,0),('02-Dec-26','02-Dec-26','PEMBAYARAN - TERIMA KASIH',500000,1)]
p.row((40,'Lembar Tagihan Kartu Kredit')); p.row((40,'RAKA PRATAMA')); p.row((40,'15-Dec-26'),(120,'02-Jan-27')); p.row((40,'4000 12** **** 5678'),dy=24); p.row((40,'Tagihan Bulan Lalu'),(-500,en(500000)))
for a,b,t,v,cr in R: p.row((40,a),(100,b),(160,t),(-500,en(v)),*([(505,'CR')] if cr else []))
p.row((40,'SUB-TOTAL'),(-500,en(426000))); p.save(); expect(f,'mandiri_credit_card',status='ready',lines=3,total_in=500000,total_out=426000,previous_bill=500000,current_bill=426000)
f='gopay.pdf'; p=Pdf(f); R=[('24/12/2026','18:10','GoPay top up','A1','GoPay Saldo',200000),('23/12/2026','07:55','Stasiun LRT Contoh','A2','GoPay Saldo',-12000),('22/12/2026','12:20','Kopi Senja','A3','GoPay Coins',-500),('22/12/2026','12:20','Kopi Senja','A4','GoPay Saldo',-24500),('20/12/2026','19:00','Sate Pak Min','A5','Jago',-68000)]
p.row((40,'E-statement Periode transaksi : 1 Desember 2026 - 25 Desember 2026')); p.row((40,'RAKA PRATAMA')); p.row((40,'Total Coins didapatkan'),(160,'Total Coins dipakai'),(280,'Total pemasukan'),(400,'Total pengeluaran')); p.row((40,'+6280000000001')); p.row((40,'100'),(160,'500'),(280,'Rp200.000'),(400,'Rp104.500'),dy=26); p.row((40,'Tanggal'),(110,'Transaksi'),(300,'ID'),(312,'transaksi'),(400,'Metode'),(430,'pembayaran'),(520,'Jumlah'),dy=18)
for d,t,m,k,w,a in R: p.row((40,d),(110,m),(300,k+'XQ'),(400,w),(520,(('-' if a<0 else '')+('' if 'Coins' in w else 'Rp')+f'{abs(a):,}'.replace(',','.'))),dy=11); p.row((40,t),(300,'ID'),dy=20)
p.save(); expect(f,'gopay',status='ready',lines=4,total_in=200000,total_out=104500,coins_used=500)
f='bibit.pdf'; p=Pdf(f)
for t in ('PT BIBIT CONTOH','Jakarta','Telp : 000','Transaction History - 01 Dec 2026 - 25 Dec 2026','Raka Pratama','Mutual Fund - IDR','Txn. Date Name Type Unit NAV Buy Value Sell Value','05 Dec 2026 Reksa Dana Contoh Pasar Uang Buy 345.1234 1,448.7600 500,000 -','12 Dec 2026 Reksa Dana Contoh Obligasi Sell 100.0000 1,520.0000 - 152,000'): p.row((40,t))
p.save(); expect(f,'bibit',status='ready',lines=2,total_buy=500000,total_sell=152000)
f='excel_template.xlsx'; w=openpyxl.Workbook(); s=w.active; s.title='Mutasi'; s['A3'],s['B3'],s['A4'],s['B4'],s['A5'],s['B5'],s['A6'],s['B6']='Nama rekening','BCA Dinda','Pemilik','Dinda','Saldo awal',0,'Saldo akhir',650000
for k,(d,a,i,o) in enumerate([(dt.datetime(2026,12,8),'Dari Jago',1000000,None),(dt.datetime(2026,12,9),'Belanja dapur',None,350000)]): 
    for c,v in enumerate((d,a,None,i,o),1): s.cell(10+k,c,v)
w.save(D+f); expect(f,'excel_template',status='ready',lines=2,total_in=1000000,total_out=350000,opening_balance=0,closing_balance=650000)
# Statements of a bank without a built-in reader, for templates. They are not in the expected list.
def unknown_bank():
    p=Pdf('unknown_bank.pdf'); R=[('01/12','GAJI CV LESTARI',None,7000000),('03/12','TRSF E-BANKING DB 0312/FTSCY','WARUNG BU TINI',-150000),('05/12','KARTU DEBIT INDOMARET MELATI','JAKARTA 0512',-85500),('31/12','BIAYA ADM',None,-15000)]; bal=op=1250000
    p.row((40,'BANK CONTOH')); p.row((40,'NAMA : RAKA PRATAMA'),(330,'NO. REKENING : 7770001234')); p.row((330,'PERIODE : DESEMBER 2026'),dy=26)
    p.row((40,'TANGGAL'),(100,'KETERANGAN'),(-440,'MUTASI'),(-550,'SALDO'),dy=18); p.row((40,'01/12'),(100,'SALDO AWAL'),(-550,en(op)))
    for d,t,more,a in R:
        bal+=a; p.row((40,d),(100,t),(-440,en(a)+(' DB' if a<0 else '')),(-550,en(bal)),dy=10)
        if more: p.row((100,more))
        else: p.y+=4
    p.y+=10; p.row((40,'SALDO AKHIR : '+en(bal))); p.save()
    bal=op; out=['No. rekening;7770005678','Nama;DINDA PRAMESWA','Tanggal;Uraian;Debet;Kredit;Saldo']
    rows=[]
    for d,t,more,a in R: bal+=a; rows.append(f'{d}/2026;"{t}; {more or "-"}";{idn(a) if a<0 else ""};{idn(a) if a>0 else ""};{idn(bal)}')
    open(D+'unknown_bank.csv','w').write('\n'.join(out+rows[::-1])+'\n')
unknown_bank()
json.dump(EXP,open('tests/expected_synthetic.json','w'),indent=2); print(len(EXP),'file')

# The full month has to look like it was downloaded after the month ended.
_full=pikepdf.open(D+'jago_pocket_full.pdf',allow_overwriting_input=True); _full.docinfo['/CreationDate']="D:20270101080000+07'00'"; _full.save(D+'jago_pocket_full.pdf')
